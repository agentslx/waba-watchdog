//! Seam 1: `pricing_analytics` polling against the fake Meta Graph server.
//! A Polling-mode WABA is polled every half hour (watermark-aware: covered
//! windows are skipped) and gets both Meta-Reported Spend and Estimated
//! Spend from volume x Rate Card. A Webhook-mode WABA is reconciled once a
//! day and only gets Meta-Reported Spend (no poller counter writes). The
//! reconcile route compares the stored counters with Meta's report and is
//! honest when Meta has no data or did not return cost.

mod common;

use common::{CUSTOMER, T0, TestApp, app, json};
use infra_cipher::{Aad, Cipher, Keyring};
use infra_event_bus::Envelope;
use infra_meta_graph::GraphClient;
use infra_meta_graph::RetryPolicy;
use infra_meta_graph::fake::{FakeMeta, FakeToken, FakeWaba};
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use serde_json::{Value, json};
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::pricing_store::DbPricingStore;
use spend::data::pricing_targets::{ConnectedWabaRow, MetaAppConnectionRow};
use spend::data::spend_store::SpendDayRow;
use spend::domain::repositories::PricingStore;

const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const DAY: i64 = 86_400;
const HALF_HOUR: i64 = 1_800;

const POLLING_WABA: &str = "1001";
const WEBHOOK_WABA: &str = "1002";
const POLLING_CONN: &str = "conn-polling";
const WEBHOOK_CONN: &str = "conn-webhook";
const META_TOKEN: &str = "EAAFakeSystemUserTokenSpend0001abcd";

async fn seed_connection(t: &TestApp, ws: &str, connection_id: &str, waba_id: &str, mode: &str) {
    let cipher = Keyring::parse(TEST_KEYRING).unwrap();
    let aad = Aad::new(&[ws, connection_id, "system_user_token"]);
    let sealed = cipher.seal(META_TOKEN.as_bytes(), &aad).unwrap();
    t.db.table::<MetaAppConnectionRow>()
        .put(&MetaAppConnectionRow {
            connection_id: connection_id.to_owned(),
            workspace_id: ws.to_owned(),
            data_mode: mode.to_owned(),
            system_user_token: Some(sealed),
        })
        .await
        .unwrap();
    t.db.table::<ConnectedWabaRow>()
        .put(&ConnectedWabaRow {
            connection_id: connection_id.to_owned(),
            waba_id: waba_id.to_owned(),
            workspace_id: ws.to_owned(),
            currency: Some("USD".to_owned()),
        })
        .await
        .unwrap();
}

fn point(
    start: i64,
    country: Option<&str>,
    pricing_type: Option<&str>,
    category: Option<&str>,
    volume: i64,
    cost: Option<&str>,
) -> Value {
    let mut p = json!({
        "start": start,
        "country": country,
        "pricing_type": pricing_type,
        "pricing_category": category,
        "volume": volume,
    });
    if let Some(cost) = cost {
        // JSON numbers keep the decimals Meta sends.
        p["cost"] = serde_json::from_str(cost).unwrap();
    } else {
        p.as_object_mut().unwrap().remove("cost");
    }
    p
}

async fn setup(meta: &FakeMeta) -> (TestApp, String) {
    let t = app();
    let mut t = t;
    t.infra.graph = GraphClient::new(
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
        meta.base_url(),
    )
    .with_retry(RetryPolicy::fast());
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    seed_connection(&t, &ws, POLLING_CONN, POLLING_WABA, "polling").await;
    seed_connection(&t, &ws, WEBHOOK_CONN, WEBHOOK_WABA, "webhook").await;
    (t, ws)
}

async fn meta_with_wabas(polling_points: Vec<Value>, webhook_points: Vec<Value>) -> FakeMeta {
    let meta = FakeMeta::start().await;
    meta.add_token(
        META_TOKEN,
        FakeToken::read_only(&[POLLING_WABA, WEBHOOK_WABA]),
    );
    meta.add_waba(
        FakeWaba::new(POLLING_WABA, "Polling WABA", "USD").pricing_points(polling_points),
    );
    meta.add_waba(
        FakeWaba::new(WEBHOOK_WABA, "Webhook WABA", "USD").pricing_points(webhook_points),
    );
    meta
}

async fn run_poll(t: &TestApp) {
    let lambda = App::new("spend", spend::app(t.infra.clone()))
        .on_events(spend::events(&t.infra))
        .on_schedule(spend::jobs(&t.infra));
    invoke_lambda(&lambda, schedule_event("poll-pricing-analytics"))
        .await
        .expect("pricing poll runs");
}

async fn deliver(t: &TestApp, ws: &str, wamid: &str, timestamp: i64, category: &str) {
    let status = MessageStatus {
        waba_id: WEBHOOK_WABA.into(),
        phone_number_id: Some("2001".into()),
        wamid: wamid.into(),
        status: MessageStatusKind::Delivered,
        timestamp,
        recipient_country: Some("BR".into()),
        recipient_hash: None,
        pricing: Some(Pricing {
            pricing_model: None,
            category: Some(category.into()),
            pricing_type: Some("regular".into()),
            subtype: None,
            billable: Some(true),
        }),
        errors: vec![],
    };
    let e = Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        timestamp,
        &status,
    )
    .unwrap()
    .with_id(wamid)
    .workspace(ws);
    t.deliver(e).await.unwrap();
}

async fn day(
    t: &TestApp,
    ws: &str,
    date: &str,
    dimension: &str,
    value: &str,
    currency: &str,
) -> Option<SpendDayRow> {
    t.db.table::<SpendDayRow>()
        .get(&SpendDayRow::key_of(ws, date, dimension, value, currency))
        .await
        .unwrap()
}

#[tokio::test]
async fn polling_waba_prices_meta_volume_and_both_modes_store_meta_spend() {
    let meta = meta_with_wabas(
        vec![
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                100,
                Some("5.00"),
            ),
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("UTILITY"),
                50,
                Some("0.25"),
            ),
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING_LITE"),
                5,
                Some("0.05"),
            ),
            point(
                T0 - HALF_HOUR,
                None,
                Some("REGULAR"),
                Some("MARKETING"),
                2,
                Some("0.01"),
            ),
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("FREE_CUSTOMER_SERVICE"),
                Some("SERVICE"),
                10,
                Some("0"),
            ),
        ],
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            20,
            Some("1.00"),
        )],
    )
    .await;
    let (t, ws) = setup(&meta).await;
    run_poll(&t).await;

    // Meta-Reported Spend is stored per WABA + day: volume always, cost when returned.
    let meta_days = DbPricingStore::new(t.db.clone())
        .meta_days(&ws, "2026-12-26", "2026-12-26")
        .await
        .unwrap();
    assert_eq!(meta_days.len(), 2, "{meta_days:?}");
    let polling = meta_days
        .iter()
        .find(|d| d.waba_id == POLLING_WABA)
        .unwrap();
    assert_eq!(polling.volume, 167);
    assert_eq!(polling.cost_micros, Some(5_310_000));
    let webhook = meta_days
        .iter()
        .find(|d| d.waba_id == WEBHOOK_WABA)
        .unwrap();
    assert_eq!(webhook.volume, 20);
    assert_eq!(webhook.cost_micros, Some(1_000_000));

    // Polling WABA also gets Estimated Spend: volume x Rate Card; unknown
    // category/country are unpriced, free service is free.
    let total = day(&t, &ws, "2026-12-26", "total", "", "USD")
        .await
        .expect("polling estimated counters");
    assert_eq!(
        (
            total.micros,
            total.messages,
            total.free_messages,
            total.unpriced_messages
        ),
        (6_590_000, 167, 10, 7)
    );
    let waba = day(&t, &ws, "2026-12-26", "waba", POLLING_WABA, "USD")
        .await
        .unwrap();
    assert_eq!((waba.micros, waba.messages), (6_590_000, 167));
    let brazil = day(&t, &ws, "2026-12-26", "market", "Brazil", "USD")
        .await
        .unwrap();
    assert_eq!(
        (brazil.micros, brazil.messages, brazil.free_messages),
        (6_590_000, 160, 10)
    );

    // Webhook WABA gets NO Estimated Spend from the poller.
    assert!(
        day(&t, &ws, "2026-12-26", "waba", WEBHOOK_WABA, "USD")
            .await
            .is_none()
    );

    // A webhook status gives the Webhook WABA its own Estimated Spend.
    deliver(&t, &ws, "w-1", T0 - HALF_HOUR, "marketing").await;
    let webhook_day = day(&t, &ws, "2026-12-26", "waba", WEBHOOK_WABA, "USD")
        .await
        .unwrap();
    assert_eq!((webhook_day.micros, webhook_day.messages), (62_500, 1));

    // Reconcile route: daily estimated vs Meta, accuracy = estimate / Meta cost.
    let r = t
        .get(
            Some(CUSTOMER),
            "/spend/reconcile?from=2026-12-26&to=2026-12-26",
        )
        .await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    let body = json(&r);
    let rows = body["days"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{body}");
    let row = &rows[0];
    assert_eq!(row["date"], "2026-12-26");
    assert_eq!(row["currency"], "USD");
    assert_eq!(row["state"], "compared");
    assert_eq!(
        row["estimated"],
        json!({
            "currency": "USD",
            "micros": 6_652_500u64,
            "messages": 168,
            "free_messages": 10,
            "unpriced_messages": 7,
        })
    );
    assert_eq!(
        row["meta"],
        json!({ "volume": 187, "cost_micros": 6_310_000 })
    );
    let accuracy = row["accuracy"].as_f64().unwrap();
    assert!(
        (accuracy - 6_652_500.0 / 6_310_000.0).abs() < 1e-12,
        "{accuracy}"
    );
    assert_eq!(row["gap_micros"], 342_500);
    assert_eq!(row["volume_gap"], -19);

    // No Meta data yet for today: honest state, no guessed accuracy.
    deliver(&t, &ws, "w-2", T0, "marketing").await;
    let r = t
        .get(
            Some(CUSTOMER),
            "/spend/reconcile?from=2026-12-27&to=2026-12-27",
        )
        .await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    let rows = &json(&r)["days"];
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(rows[0]["state"], "no_meta_data");
    assert_eq!(rows[0]["meta"], Value::Null);
    assert_eq!(rows[0]["accuracy"], Value::Null);
    assert_eq!(rows[0]["estimated"]["micros"], 62_500);

    // The same covered window is not polled or counted twice.
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].waba_id, POLLING_WABA);
    assert_eq!(calls[0].start, T0 - 2 * DAY);
    assert_eq!(calls[0].end, T0);
    assert_eq!(calls[1].waba_id, WEBHOOK_WABA);
    run_poll(&t).await;
    assert_eq!(meta.pricing_calls().len(), 2);
    let total = day(&t, &ws, "2026-12-26", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(total.micros, 6_590_000 + 62_500);
}

#[tokio::test]
async fn polling_runs_every_half_hour_and_webhook_mode_reconciles_daily() {
    let meta = meta_with_wabas(
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            10,
            Some("0.625"),
        )],
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            5,
            Some("0.3125"),
        )],
    )
    .await;
    let (t, _ws) = setup(&meta).await;

    run_poll(&t).await;
    assert_eq!(
        meta.pricing_calls().len(),
        2,
        "initial run polls both modes"
    );

    t.clock.set(T0 + HALF_HOUR);
    run_poll(&t).await;
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 3, "only the Polling WABA runs every 30 min");
    assert_eq!(calls[2].waba_id, POLLING_WABA);
    assert_eq!(calls[2].start, T0);
    assert_eq!(calls[2].end, T0 + HALF_HOUR);

    // Same covered window: no Meta call.
    run_poll(&t).await;
    assert_eq!(meta.pricing_calls().len(), 3);

    // Next UTC day: the Webhook WABA reconciles once more, from its watermark.
    t.clock.set(T0 + DAY);
    run_poll(&t).await;
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert_eq!(calls[3].waba_id, POLLING_WABA);
    assert_eq!(calls[3].start, T0 + HALF_HOUR);
    assert_eq!(calls[3].end, T0 + DAY);
    assert_eq!(calls[4].waba_id, WEBHOOK_WABA);
    assert_eq!(calls[4].start, T0);
    assert_eq!(calls[4].end, T0 + DAY);
}

#[tokio::test]
async fn a_response_without_cost_still_estimates_and_reports_cost_not_returned() {
    let meta = meta_with_wabas(
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            10,
            None,
        )],
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            5,
            None,
        )],
    )
    .await;
    let (t, ws) = setup(&meta).await;
    run_poll(&t).await;

    let meta_days = DbPricingStore::new(t.db.clone())
        .meta_days(&ws, "2026-12-26", "2026-12-26")
        .await
        .unwrap();
    assert_eq!(meta_days.len(), 2);
    assert!(meta_days.iter().all(|d| d.cost_micros.is_none()));
    assert_eq!(
        meta_days
            .iter()
            .find(|d| d.waba_id == POLLING_WABA)
            .unwrap()
            .volume,
        10
    );

    // Polling estimated spend comes from volume x Rate Card even without Meta cost.
    let total = day(&t, &ws, "2026-12-26", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!((total.micros, total.messages), (625_000, 10));

    // Webhook estimated spend still comes only from webhook statuses.
    deliver(&t, &ws, "w-1", T0 - HALF_HOUR, "marketing").await;

    let r = t
        .get(
            Some(CUSTOMER),
            "/spend/reconcile?from=2026-12-26&to=2026-12-26",
        )
        .await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    let rows = &json(&r)["days"];
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["state"], "cost_not_returned");
    assert_eq!(
        rows[0]["meta"],
        json!({ "volume": 15, "cost_micros": null })
    );
    assert_eq!(rows[0]["accuracy"], Value::Null);
    assert_eq!(rows[0]["gap_micros"], Value::Null);
    assert_eq!(rows[0]["estimated"]["micros"], 625_000 + 62_500);
}

#[tokio::test]
async fn a_failed_poll_does_not_advance_the_watermark_and_the_next_run_retries() {
    let meta = meta_with_wabas(
        vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            10,
            Some("0.625"),
        )],
        vec![],
    )
    .await;
    let (t, ws) = setup(&meta).await;
    meta.revoke_token(META_TOKEN);
    run_poll(&t).await;
    let store = DbPricingStore::new(t.db.clone());
    assert!(
        store
            .meta_days(&ws, "2026-12-26", "2026-12-26")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .covered_until(POLLING_WABA, "pricing_analytics")
            .await
            .unwrap()
            .is_none()
    );

    meta.add_token(
        META_TOKEN,
        FakeToken::read_only(&[POLLING_WABA, WEBHOOK_WABA]),
    );
    run_poll(&t).await;
    assert_eq!(
        store
            .meta_days(&ws, "2026-12-26", "2026-12-26")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn reconcile_route_requires_auth_and_valid_dates() {
    let meta = meta_with_wabas(vec![], vec![]).await;
    let (t, _ws) = setup(&meta).await;
    let r = t
        .get(None, "/spend/reconcile?from=2026-12-26&to=2026-12-26")
        .await;
    assert_eq!(r.status.as_u16(), 401, "{}", r.body);
    assert_eq!(json(&r)["code"], "unauthorized");
    for uri in [
        "/spend/reconcile",
        "/spend/reconcile?from=2026-12-26",
        "/spend/reconcile?from=bad&to=2026-12-26",
        "/spend/reconcile?from=2026-12-28&to=2026-12-26",
    ] {
        let r = t.get(Some(CUSTOMER), uri).await;
        assert_eq!(r.status.as_u16(), 400, "{uri}: {}", r.body);
        assert_eq!(json(&r)["code"], "invalid_query", "{uri}");
    }
}
