//! Seam 1: per-template analytics opt-in, daily poll (batches of at most
//! 10 Template ids, watermark-aware), per-Template volume storage and
//! Reclassification cost impact (volume × price gap), including the honest
//! unknown state and webhook volume without consent (ticket 38).

mod common;

use std::time::Duration;

use async_trait::async_trait;
use common::{CUSTOMER, T0, TestApp, app_with_graph, product_flags};
use infra_cipher::Aad;
use infra_db::Query;
use infra_event_bus::Envelope;
use infra_meta_graph::fake::{FakeMeta, FakeToken, FakeWaba};
use infra_meta_graph::{Error as GraphError, GraphClient, RetryPolicy};
use serde_json::json;
use shared_entities::cost_impact::CostImpactUnknown;
use shared_entities::observation::{
    self, MessageStatus, MessageStatusKind, TemplateRef, TemplateState,
};
use shared_entities::reclassification::{ReclassificationDetected, event_types};
use templates::data::datasources::analytics_datasource::{
    ConnectedWabaTargetRow, MetaAppConnectionTargetRow, RateCardSnapshotRow, RateMarketRow,
    TemplateWebhookVolumeDailyRow,
};
use templates::domain::entities::analytics::day_of;
use templates::domain::repositories::{StoreError, TemplateAnalyticsStore, VolumeAttempt};
use templates::domain::usecases::record_webhook_volume::{WRITE_RETRIES, record_webhook_volume};
use templates::domain::usecases::template_analytics::{POLL_TEMPLATE_ANALYTICS_JOB, day_start};

const DAY: i64 = 86_400;
const WABA: &str = "1001";
const CONN: &str = "conn-1";
const TOKEN: &str = "EAAFakeSystemUserTokenForAnalytics0001";

fn state(template_id: &str, category: &str, correct: Option<&str>, at: i64) -> TemplateState {
    state_of(WABA, template_id, category, correct, at)
}

fn state_of(
    waba_id: &str,
    template_id: &str,
    category: &str,
    correct: Option<&str>,
    at: i64,
) -> TemplateState {
    TemplateState {
        template: TemplateRef {
            waba_id: waba_id.into(),
            template_id: template_id.into(),
            name: Some(format!("template_{template_id}")),
            language: Some("en_US".into()),
        },
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: correct.map(Into::into),
        previous_category: None,
        components: Some(json!([{"type": "BODY", "text": "Order {{1}} shipped"}]).to_string()),
        content_sha256: format!("sha-{template_id}"),
        observed_at: at,
    }
}

fn state_env(ws: &str, s: &TemplateState) -> Envelope {
    Envelope::new(
        observation::event_types::TEMPLATE_STATE,
        observation::VERSION,
        s.observed_at,
        s,
    )
    .unwrap()
    .with_id(format!(
        "state-{}-{}",
        s.template.template_id, s.observed_at
    ))
    .workspace(ws)
}

fn message_env(ws: &str, s: &MessageStatus, id: &str) -> Envelope {
    Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        s.timestamp,
        s,
    )
    .unwrap()
    .with_id(id)
    .workspace(ws)
}

fn delivered(wamid: &str, template_id: &str, at: i64) -> MessageStatus {
    delivered_of(WABA, wamid, template_id, at)
}

fn delivered_of(waba_id: &str, wamid: &str, template_id: &str, at: i64) -> MessageStatus {
    MessageStatus {
        waba_id: waba_id.into(),
        phone_number_id: Some("2001".into()),
        wamid: wamid.into(),
        status: MessageStatusKind::Delivered,
        timestamp: at,
        recipient_country: Some("US".into()),
        recipient_hash: None,
        pricing: None,
        errors: vec![],
        template_id: Some(template_id.into()),
    }
}

async fn seed_target(app: &TestApp, ws: &str, waba_id: &str, token: &str, currency: &str) {
    let sealed = app
        .infra
        .cipher
        .seal(
            token.as_bytes(),
            &Aad::new(&[ws, CONN, "system_user_token"]),
        )
        .unwrap();
    app.db
        .table::<MetaAppConnectionTargetRow>()
        .put(&MetaAppConnectionTargetRow {
            connection_id: CONN.into(),
            workspace_id: ws.into(),
            data_mode: "polling".into(),
            system_user_token: Some(sealed),
        })
        .await
        .unwrap();
    app.db
        .table::<ConnectedWabaTargetRow>()
        .put(&ConnectedWabaTargetRow {
            connection_id: CONN.into(),
            waba_id: waba_id.into(),
            workspace_id: ws.into(),
            currency: Some(currency.into()),
        })
        .await
        .unwrap();
}

fn market(currency: &str, marketing: i64, utility: i64) -> RateMarketRow {
    RateMarketRow {
        currency: currency.into(),
        marketing: Some(marketing),
        utility: Some(utility),
        authentication: None,
        authentication_international: None,
    }
}

async fn seed_rate_card(app: &TestApp) {
    app.db
        .table::<RateCardSnapshotRow>()
        .put(&RateCardSnapshotRow {
            id: "2026-10-01".into(),
            effective_from: "2026-10-01".into(),
            source: "repo".into(),
            uploaded_at: 0,
            markets: vec![RateMarketRow {
                currency: "USD".into(),
                marketing: Some(25_000),
                utility: Some(3_400),
                authentication: None,
                authentication_international: None,
            }],
        })
        .await
        .unwrap();
}

async fn setup(meta: &FakeMeta) -> (TestApp, String) {
    let graph = GraphClient::new(infra_http::client(Duration::from_secs(5)), meta.base_url())
        .with_retry(RetryPolicy::fast());
    let app = app_with_graph(None, true, product_flags(), graph);
    let ws = app.sign_up().await;
    seed_rate_card(&app).await;
    (app, ws)
}

fn analytics_points(
    template_id: &str,
    day_start_ts: i64,
    delivered: i64,
) -> Vec<serde_json::Value> {
    vec![json!({
        "template_id": template_id,
        "start": day_start_ts,
        "end": day_start_ts + DAY,
        "sent": delivered + 5,
        "delivered": delivered,
    })]
}

fn signals(app: &TestApp) -> Vec<ReclassificationDetected> {
    app.bus
        .published_of(event_types::RECLASSIFICATION_DETECTED)
        .into_iter()
        .map(|e| e.decode().unwrap())
        .collect()
}

#[tokio::test]
async fn consent_gates_the_poller_and_volume_and_cost_impact_follow() {
    let meta = FakeMeta::start().await;
    let day = day_start(T0) - DAY;
    meta.add_waba(
        FakeWaba::new(WABA, "Acme", "USD")
            .template("3001", "order_update", "en_US", "APPROVED", "UTILITY")
            .template_analytics_points(analytics_points("3001", day, 1_000)),
    );
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;
    app.deliver(state_env(&ws, &state("3001", "UTILITY", None, T0)))
        .await
        .unwrap();

    // No consent yet: the scheduled poller makes no Meta call.
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    assert!(
        meta.template_analytics_calls().is_empty(),
        "consent gates the poller"
    );
    let before = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(before.body["volume"], json!(null));
    assert_eq!(before.body["cost_impact"], json!(null));

    // Explicit consent enables Meta's permanent opt-in and records who/when.
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": CONN, "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.body);
    assert_eq!(res.body["consent"]["waba_id"], WABA);
    assert_eq!(
        res.body["consent"]["consented_by_email"],
        "cus@acme.example"
    );
    assert_eq!(res.body["consent"]["consented_at"], T0);
    assert!(meta.insights_enabled(WABA), "Meta opt-in was enabled");

    // Now the poller reads Meta: one batch, stored per-Template volume.
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    let calls = meta.template_analytics_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].template_ids, vec!["3001".to_string()]);
    assert_eq!(calls[0].end, day_start(T0));
    assert_eq!(calls[0].start, day_start(T0) - 30 * DAY);

    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    assert_eq!(detail.body["volume"]["volume"], 1_000);
    assert_eq!(detail.body["volume"]["source"], "analytics");
    // Only one covered day was summed: the honest period, not the window.
    assert_eq!(detail.body["volume"]["period_days"], 1);
    assert_eq!(detail.body["cost_impact"], json!(null), "not flagged yet");
    assert_eq!(
        day_of(day),
        "2027-01-14",
        "the stored row is the Meta UTC day"
    );

    // Watermark advanced: a second run the same day makes no Meta call.
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    assert_eq!(meta.template_analytics_calls().len(), 1);

    // The next day reads only the new completed day (from the watermark).
    app.clock.advance(DAY);
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    let calls = meta.template_analytics_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].start, day_start(T0));
    assert_eq!(calls[1].end, day_start(T0) + DAY);

    // Meta announces the change: signal and Template detail carry the impact.
    app.deliver(state_env(
        &ws,
        &state("3001", "UTILITY", Some("MARKETING"), T0 + DAY),
    ))
    .await
    .unwrap();
    let signals = signals(&app);
    assert_eq!(signals.len(), 1);
    let impact = signals[0].cost_impact.as_ref().expect("cost impact known");
    assert_eq!(impact.volume, 1_000);
    assert_eq!(impact.currency, "USD");
    assert_eq!(impact.gap_min_micros, 21_600);
    assert_eq!(impact.gap_max_micros, 21_600);
    assert_eq!(impact.min_micros, 21_600_000);
    assert_eq!(impact.max_micros, 21_600_000);
    assert!(!impact.converted);

    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(detail.body["cost_impact"]["min_micros"], 21_600_000);
    assert_eq!(detail.body["cost_impact"]["max_micros"], 21_600_000);
    assert_eq!(detail.body["cost_impact"]["volume"], 1_000);
    assert_eq!(detail.body["cost_impact"]["period_days"], 1);
}

#[tokio::test]
async fn batching_never_exceeds_ten_template_ids() {
    let meta = FakeMeta::start().await;
    meta.add_waba(FakeWaba::new(WABA, "Acme", "USD"));
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;
    for i in 1..=23 {
        let id = format!("40{i:02}");
        app.deliver(state_env(&ws, &state(&id, "UTILITY", None, T0)))
            .await
            .unwrap();
    }
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": CONN, "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.body);

    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    let calls = meta.template_analytics_calls();
    assert_eq!(calls.len(), 3);
    let sizes: Vec<usize> = calls.iter().map(|c| c.template_ids.len()).collect();
    assert_eq!(sizes, vec![10, 10, 3]);
    assert!(calls.iter().all(|c| c.template_ids.len() <= 10));
}

#[tokio::test]
async fn webhook_statuses_with_a_template_id_give_volume_without_opt_in() {
    let meta = FakeMeta::start().await;
    meta.add_waba(FakeWaba::new(WABA, "Acme", "USD"));
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    app.deliver(state_env(&ws, &state("3001", "UTILITY", None, T0)))
        .await
        .unwrap();

    // The same delivered status twice counts once (wamid dedupe).
    let status = delivered("wamid-1", "3001", T0);
    app.deliver(message_env(&ws, &status, "msg-1"))
        .await
        .unwrap();
    app.deliver(message_env(&ws, &status, "msg-1-again"))
        .await
        .unwrap();
    assert!(meta.template_analytics_calls().is_empty(), "no opt-in");
    assert!(!meta.insights_enabled(WABA));

    app.deliver(state_env(
        &ws,
        &state("3001", "UTILITY", Some("MARKETING"), T0 + 3600),
    ))
    .await
    .unwrap();
    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(detail.body["volume"]["volume"], 1);
    assert_eq!(detail.body["volume"]["source"], "webhook");
    assert_eq!(detail.body["cost_impact"]["volume"], 1);
    assert_eq!(detail.body["cost_impact"]["min_micros"], 21_600);
    assert_eq!(signals(&app)[0].cost_impact.as_ref().unwrap().volume, 1);
}

#[tokio::test]
async fn unknown_volume_is_reported_honestly() {
    let meta = FakeMeta::start().await;
    meta.add_waba(FakeWaba::new(WABA, "Acme", "USD"));
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    app.deliver(state_env(&ws, &state("3001", "UTILITY", None, T0)))
        .await
        .unwrap();
    app.deliver(state_env(
        &ws,
        &state("3001", "UTILITY", Some("MARKETING"), T0 + DAY),
    ))
    .await
    .unwrap();
    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(detail.body["volume"], json!(null));
    assert_eq!(detail.body["cost_impact"], json!(null));
    let s = signals(&app);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].cost_impact, None, "never guess volume");
    assert_eq!(
        s[0].cost_impact_unknown,
        Some(CostImpactUnknown::Volume),
        "the signal says the volume was the missing fact"
    );
}

#[tokio::test]
async fn consent_route_needs_an_owner_and_a_connected_waba() {
    let meta = FakeMeta::start().await;
    meta.add_waba(FakeWaba::new(WABA, "Acme", "USD"));
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;

    let unauth = app.get("/templates/analytics/consents", None).await;
    assert_eq!(unauth.status, 401);
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": "missing", "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 404, "{}", res.body);

    let list = app
        .get("/templates/analytics/consents", Some(CUSTOMER))
        .await;
    assert_eq!(list.status, 200);
    assert_eq!(list.body["consents"], json!([]));
}

#[tokio::test]
async fn template_analytics_is_refused_until_the_consent_flow_enables_the_opt_in() {
    let meta = FakeMeta::start().await;
    meta.add_waba(FakeWaba::new(WABA, "Acme", "USD").template(
        "3001",
        "order_update",
        "en_US",
        "APPROVED",
        "UTILITY",
    ));
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;

    // Like real Meta: without the opt-in the edge answers a permission error.
    let graph = GraphClient::new(infra_http::client(Duration::from_secs(5)), meta.base_url())
        .with_retry(RetryPolicy::fast());
    let err = graph
        .template_analytics(TOKEN, WABA, &["3001".to_string()], 0, 100)
        .await
        .unwrap_err();
    assert!(
        matches!(err, GraphError::PermissionDenied { .. }),
        "expected a permission error, got {err:?}"
    );
    assert!(!meta.insights_enabled(WABA));

    // The consent flow enables Meta's permanent opt-in; the same call works.
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": CONN, "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.body);
    assert!(meta.insights_enabled(WABA), "consent enabled the opt-in");
    let points = graph
        .template_analytics(TOKEN, WABA, &["3001".to_string()], 0, 100)
        .await
        .unwrap();
    assert!(points.is_empty(), "no data points seeded for the window");
}

#[tokio::test]
async fn a_throttled_call_leaves_the_watermark_unchanged_and_the_window_is_retried() {
    let meta = FakeMeta::start().await;
    let day = day_start(T0) - DAY;
    meta.add_waba(
        FakeWaba::new(WABA, "Acme", "USD")
            .template("3001", "order_update", "en_US", "APPROVED", "UTILITY")
            .template_analytics_points(analytics_points("3001", day, 500)),
    );
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;
    app.deliver(state_env(&ws, &state("3001", "UTILITY", None, T0)))
        .await
        .unwrap();
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": CONN, "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.body);

    // Meta throttles the call beyond the retry budget: the run fails.
    meta.throttle_next(1, 80008, Some(1));
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    assert!(
        meta.template_analytics_calls().is_empty(),
        "the throttled call never answered"
    );
    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(
        detail.body["volume"],
        json!(null),
        "nothing stored on a failed run"
    );

    // The watermark never advanced: the next run retries the same window.
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    let calls = meta.template_analytics_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].start, day_start(T0) - 30 * DAY, "first-run window");
    assert_eq!(calls[0].end, day_start(T0));
    let detail = app.get("/templates/catalog/3001", Some(CUSTOMER)).await;
    assert_eq!(detail.body["volume"]["volume"], 500);

    // The retried window succeeded: the day is covered, no new call.
    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    assert_eq!(meta.template_analytics_calls().len(), 1, "covered");
}

#[tokio::test]
async fn only_the_consented_waba_is_polled() {
    let other = "1002";
    let day = day_start(T0) - DAY;
    let meta = FakeMeta::start().await;
    meta.add_waba(
        FakeWaba::new(WABA, "Acme", "USD")
            .template("3001", "order_update", "en_US", "APPROVED", "UTILITY")
            .template_analytics_points(analytics_points("3001", day, 100)),
    );
    meta.add_waba(
        FakeWaba::new(other, "Beta", "USD")
            .template("3002", "receipt", "en_US", "APPROVED", "UTILITY")
            .template_analytics_points(analytics_points("3002", day, 50)),
    );
    meta.add_token(TOKEN, FakeToken::read_only(&[WABA, other]));
    let (app, ws) = setup(&meta).await;
    seed_target(&app, &ws, WABA, TOKEN, "USD").await;
    seed_target(&app, &ws, other, TOKEN, "USD").await;
    app.deliver(state_env(&ws, &state("3001", "UTILITY", None, T0)))
        .await
        .unwrap();
    app.deliver(state_env(
        &ws,
        &state_of(other, "3002", "UTILITY", None, T0),
    ))
    .await
    .unwrap();
    // Consent only for the first WABA.
    let res = app
        .post(
            "/templates/analytics/consents",
            Some(CUSTOMER),
            json!({"connection_id": CONN, "waba_id": WABA}),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.body);

    app.run_job(POLL_TEMPLATE_ANALYTICS_JOB).await;
    let calls = meta.template_analytics_calls();
    assert_eq!(calls.len(), 1, "the WABA without consent is never polled");
    assert_eq!(calls[0].waba_id, WABA);
    assert_eq!(calls[0].template_ids, vec!["3001".to_string()]);
    assert!(
        !meta.insights_enabled(other),
        "no Meta opt-in without consent"
    );
}

#[tokio::test]
async fn cost_impact_prefers_the_wabas_currency_when_the_card_has_several() {
    let eur = "7001";
    let jpy = "7002";
    let meta = FakeMeta::start().await;
    meta.add_token(TOKEN, FakeToken::read_only(&[eur, jpy]));
    let (app, ws) = setup(&meta).await;
    // One card, markets in two currencies (two EUR rows -> a range).
    app.db
        .table::<RateCardSnapshotRow>()
        .put(&RateCardSnapshotRow {
            id: "2026-10-01".into(),
            effective_from: "2026-10-01".into(),
            source: "repo".into(),
            uploaded_at: 0,
            markets: vec![
                market("USD", 25_000, 3_400),
                market("EUR", 30_000, 4_000),
                market("EUR", 35_000, 4_000),
            ],
        })
        .await
        .unwrap();
    seed_target(&app, &ws, eur, TOKEN, "EUR").await;
    seed_target(&app, &ws, jpy, TOKEN, "JPY").await;

    // Webhook volume for both WABAs, then the same Reclassification each.
    for (waba, template_id) in [(eur, "8001"), (jpy, "8002")] {
        app.deliver(state_env(
            &ws,
            &state_of(waba, template_id, "UTILITY", None, T0),
        ))
        .await
        .unwrap();
        app.deliver(message_env(
            &ws,
            &delivered_of(waba, &format!("wamid-{template_id}"), template_id, T0),
            &format!("msg-{template_id}"),
        ))
        .await
        .unwrap();
        app.deliver(state_env(
            &ws,
            &state_of(waba, template_id, "UTILITY", Some("MARKETING"), T0 + 3600),
        ))
        .await
        .unwrap();
    }

    // The EUR WABA: the well-defined range in its own currency.
    let detail = app.get("/templates/catalog/8001", Some(CUSTOMER)).await;
    let impact = &detail.body["cost_impact"];
    assert_eq!(impact["currency"], "EUR");
    assert_eq!(impact["gap_min_micros"], 26_000);
    assert_eq!(impact["gap_max_micros"], 31_000);
    assert_eq!(impact["min_micros"], 26_000);
    assert_eq!(impact["max_micros"], 31_000);
    assert_eq!(impact["volume"], 1);
    assert!(!impact["converted"].as_bool().unwrap());
    let eur_signal = signals(&app)
        .into_iter()
        .find(|s| s.template_id == "8001")
        .unwrap();
    assert_eq!(
        eur_signal.cost_impact.as_ref().unwrap().gap_min_micros,
        26_000
    );

    // The JPY WABA: the card has no JPY market, so the gap is the missing
    // fact (never a guessed currency), and the signal says so.
    let detail = app.get("/templates/catalog/8002", Some(CUSTOMER)).await;
    assert_eq!(detail.body["cost_impact"], json!(null));
    let jpy_signal = signals(&app)
        .into_iter()
        .find(|s| s.template_id == "8002")
        .unwrap();
    assert_eq!(jpy_signal.cost_impact, None);
    assert_eq!(jpy_signal.cost_impact_unknown, Some(CostImpactUnknown::Gap));
}

#[tokio::test]
async fn a_webhook_status_with_an_invalid_template_id_writes_no_volume() {
    let meta = FakeMeta::start().await;
    let (app, ws) = setup(&meta).await;
    // Anything but a Meta Template id (ASCII digits, 1-32) is skipped: it
    // must never become a sort key.
    app.deliver(message_env(
        &ws,
        &delivered("wamid-bad", "../inject-an-id", T0),
        "msg-bad",
    ))
    .await
    .unwrap();
    let rows = app
        .db
        .table::<TemplateWebhookVolumeDailyRow>()
        .query(Query::partition(&ws))
        .await
        .unwrap();
    assert!(rows.items.is_empty(), "invalid id: nothing written");

    // A valid id is counted as before.
    app.deliver(message_env(&ws, &delivered("wamid-1", "3001", T0), "msg-1"))
        .await
        .unwrap();
    let rows = app
        .db
        .table::<TemplateWebhookVolumeDailyRow>()
        .query(Query::partition(&ws))
        .await
        .unwrap();
    assert_eq!(rows.items.len(), 1);
    assert_eq!(rows.items[0].delivered, 1);
    assert_eq!(rows.items[0].template_id, "3001");
}

// ---- webhook volume retry policy (Seam 2) ------------------------------------

/// Store double: answers `try_record_webhook_volume` from a script and
/// counts attempts. Nothing else is used.
struct ScriptedVolume {
    script: std::sync::Mutex<Vec<VolumeAttempt>>,
    attempts: std::sync::Mutex<usize>,
}

impl ScriptedVolume {
    fn answers_with(script: Vec<VolumeAttempt>) -> Self {
        ScriptedVolume {
            script: std::sync::Mutex::new(script),
            attempts: std::sync::Mutex::new(0),
        }
    }
}

#[async_trait]
impl TemplateAnalyticsStore for ScriptedVolume {
    async fn try_record_webhook_volume(
        &self,
        _workspace_id: &str,
        _waba_id: &str,
        _template_id: &str,
        _wamid: &str,
        _date: &str,
        _at: i64,
    ) -> Result<VolumeAttempt, StoreError> {
        let mut attempts = self.attempts.lock().expect("attempts");
        *attempts += 1;
        let script = self.script.lock().expect("script");
        Ok(script[(*attempts - 1).min(script.len() - 1)])
    }

    async fn templates_of_waba(
        &self,
        _workspace_id: &str,
        _waba_id: &str,
    ) -> Result<Vec<String>, StoreError> {
        unimplemented!("not part of this test")
    }
    async fn watermark(&self, _waba_id: &str) -> Result<Option<i64>, StoreError> {
        unimplemented!("not part of this test")
    }
    async fn set_watermark(&self, _waba_id: &str, _at: i64) -> Result<(), StoreError> {
        unimplemented!("not part of this test")
    }
    async fn save_analytics_volumes(
        &self,
        _workspace_id: &str,
        _rows: &[templates::domain::entities::analytics::VolumeDay],
    ) -> Result<(), StoreError> {
        unimplemented!("not part of this test")
    }
    async fn analytics_volumes(
        &self,
        _workspace_id: &str,
        _template_id: &str,
        _from_date: &str,
        _to_date: &str,
    ) -> Result<Vec<templates::domain::entities::analytics::VolumeDay>, StoreError> {
        unimplemented!("not part of this test")
    }
    async fn webhook_volumes(
        &self,
        _workspace_id: &str,
        _template_id: &str,
        _from_date: &str,
        _to_date: &str,
    ) -> Result<Vec<templates::domain::entities::analytics::VolumeDay>, StoreError> {
        unimplemented!("not part of this test")
    }
}

#[tokio::test]
async fn webhook_volume_retries_a_moved_daily_row_and_then_counts() {
    let store = ScriptedVolume::answers_with(vec![
        VolumeAttempt::Conflict,
        VolumeAttempt::Conflict,
        VolumeAttempt::Counted,
    ]);
    let counted = record_webhook_volume(&store, "ws", WABA, "3001", "wamid-1", "2027-01-15", T0)
        .await
        .unwrap();
    assert!(counted);
    assert_eq!(*store.attempts.lock().unwrap(), 3);
}

#[tokio::test]
async fn webhook_volume_exhaustion_hands_the_event_back_to_the_bus_uncounted() {
    // The daily row keeps moving (another writer wins every time): after
    // the retry budget the write gives up with `Conflict`, so the bus
    // redelivers the event instead of silently dropping the message.
    let store = ScriptedVolume::answers_with(vec![VolumeAttempt::Conflict]);
    let err = record_webhook_volume(&store, "ws", WABA, "3001", "wamid-1", "2027-01-15", T0)
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Conflict), "got {err:?}");
    assert_eq!(*store.attempts.lock().unwrap(), WRITE_RETRIES);
}

#[tokio::test]
async fn an_already_counted_wamid_is_not_counted_twice() {
    let store = ScriptedVolume::answers_with(vec![VolumeAttempt::Duplicate]);
    let counted = record_webhook_volume(&store, "ws", WABA, "3001", "wamid-1", "2027-01-15", T0)
        .await
        .unwrap();
    assert!(!counted);
    assert_eq!(*store.attempts.lock().unwrap(), 1);
}
