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
use ingest::data::coverage_impl::DbCoverageWatermarks;
use ingest::domain::entities::coverage_watermark::DataKind;
use ingest::domain::repositories::CoverageWatermarks;
use serde_json::{Value, json};
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::graph_pricing::GraphPricing;
use spend::data::pricing_store::DbPricingStore;
use spend::data::pricing_targets::{ConnectedWabaRow, DbPricingTargets, MetaAppConnectionRow};
use spend::data::spend_store::{DirectoryInfo, SpendDayRow};
use spend::domain::entities::meta_spend::{MetaReportedDay, PRICING_ANALYTICS_KIND};
use spend::domain::repositories::{DayAdd, MetaDayAdd, PricingStore, RepoError};
use spend::domain::usecases::poll_pricing::{PricingPorts, poll_pricing};

const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const DAY: i64 = 86_400;
const HALF_HOUR: i64 = 1_800;
const HOUR: i64 = 3_600;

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
    deliver_for(t, ws, WEBHOOK_WABA, wamid, timestamp, category).await;
}

async fn deliver_for(
    t: &TestApp,
    ws: &str,
    waba_id: &str,
    wamid: &str,
    timestamp: i64,
    category: &str,
) {
    let status = MessageStatus {
        waba_id: waba_id.into(),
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

    // The same covered window is not polled or counted twice. The initial
    // 2-day lookback is split into two UTC-day chunks per WABA.
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert_eq!(calls[0].waba_id, POLLING_WABA);
    assert_eq!((calls[0].start, calls[0].end), (T0 - 2 * DAY, T0 - DAY));
    assert_eq!(calls[1].waba_id, POLLING_WABA);
    assert_eq!((calls[1].start, calls[1].end), (T0 - DAY, T0));
    assert_eq!(calls[2].waba_id, WEBHOOK_WABA);
    assert_eq!((calls[2].start, calls[2].end), (T0 - 2 * DAY, T0 - DAY));
    assert_eq!(calls[3].waba_id, WEBHOOK_WABA);
    assert_eq!((calls[3].start, calls[3].end), (T0 - DAY, T0));
    run_poll(&t).await;
    assert_eq!(meta.pricing_calls().len(), 4);
    let total = day(&t, &ws, "2026-12-26", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(total.micros, 6_590_000 + 62_500);
}

#[tokio::test]
async fn polling_runs_every_half_hour_and_webhook_mode_reconciles_daily() {
    // Seed each later window with its own point; the fake answers only the
    // requested [start, end) window (like real Meta).
    let meta = meta_with_wabas(
        vec![
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                10,
                Some("0.625"),
            ),
            point(
                T0,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                11,
                Some("0.6875"),
            ),
            point(
                T0 + HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                12,
                Some("0.75"),
            ),
        ],
        vec![
            point(
                T0 - HALF_HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                5,
                Some("0.3125"),
            ),
            point(
                T0 + HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                6,
                Some("0.375"),
            ),
        ],
    )
    .await;
    let (t, ws) = setup(&meta).await;

    run_poll(&t).await;
    assert_eq!(
        meta.pricing_calls().len(),
        4,
        "initial run polls both modes in two UTC-day chunks each"
    );

    t.clock.set(T0 + HALF_HOUR);
    run_poll(&t).await;
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 5, "only the Polling WABA runs every 30 min");
    assert_eq!(calls[4].waba_id, POLLING_WABA);
    assert_eq!((calls[4].start, calls[4].end), (T0, T0 + HALF_HOUR));

    // Same covered window: no Meta call.
    run_poll(&t).await;
    assert_eq!(meta.pricing_calls().len(), 5);

    // Next UTC day: the Webhook WABA reconciles once more, from its watermark.
    t.clock.set(T0 + DAY);
    run_poll(&t).await;
    let calls = meta.pricing_calls();
    assert_eq!(calls.len(), 7, "{calls:?}");
    assert_eq!(calls[5].waba_id, POLLING_WABA);
    assert_eq!((calls[5].start, calls[5].end), (T0 + HALF_HOUR, T0 + DAY));
    assert_eq!(calls[6].waba_id, WEBHOOK_WABA);
    assert_eq!((calls[6].start, calls[6].end), (T0, T0 + DAY));

    // Each point was counted once in its own window.
    let meta_days = DbPricingStore::new(t.db.clone())
        .meta_days(&ws, "2026-12-27", "2026-12-27")
        .await
        .unwrap();
    let polling = meta_days
        .iter()
        .find(|d| d.waba_id == POLLING_WABA)
        .unwrap();
    assert_eq!(polling.volume, 11 + 12);
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(total.messages, 11 + 12);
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
async fn a_wide_stale_window_progresses_chunk_by_chunk() {
    let meta = FakeMeta::start().await;
    meta.add_token(
        META_TOKEN,
        FakeToken::read_only(&[POLLING_WABA, WEBHOOK_WABA]),
    );
    meta.add_waba(
        FakeWaba::new(POLLING_WABA, "Polling WABA", "USD").pricing_points(vec![
            point(
                T0 - 3 * DAY + HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                10,
                Some("0.625"),
            ),
            point(
                T0 - 2 * DAY + HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                20,
                Some("1.25"),
            ),
            point(
                T0 - DAY + HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                30,
                Some("1.875"),
            ),
        ]),
    );
    meta.add_waba(FakeWaba::new(WEBHOOK_WABA, "Webhook WABA", "USD"));
    let (t, ws) = setup(&meta).await;
    DbCoverageWatermarks::new(t.db.clone())
        .polled(POLLING_WABA, DataKind::PricingAnalytics, T0 - 3 * DAY)
        .await
        .unwrap();

    run_poll(&t).await;

    let calls: Vec<_> = meta
        .pricing_calls()
        .into_iter()
        .filter(|c| c.waba_id == POLLING_WABA)
        .collect();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!((calls[0].start, calls[0].end), (T0 - 3 * DAY, T0 - 2 * DAY));
    assert_eq!((calls[1].start, calls[1].end), (T0 - 2 * DAY, T0 - DAY));
    assert_eq!((calls[2].start, calls[2].end), (T0 - DAY, T0));

    let store = DbPricingStore::new(t.db.clone());
    assert_eq!(
        store
            .covered_until(POLLING_WABA, PRICING_ANALYTICS_KIND)
            .await
            .unwrap(),
        Some(T0),
        "each chunk advanced the durable watermark"
    );
    let meta_days = store
        .meta_days(&ws, "2026-12-24", "2026-12-26")
        .await
        .unwrap();
    assert_eq!(meta_days.len(), 3, "{meta_days:?}");
    assert_eq!(
        meta_days.iter().map(|d| d.volume).sum::<i64>(),
        10 + 20 + 30
    );
    for (date, volume) in [("2026-12-24", 10), ("2026-12-25", 20), ("2026-12-26", 30)] {
        let total = day(&t, &ws, date, "total", "", "USD").await.unwrap();
        assert_eq!(total.messages, volume, "{date}");
    }
}

#[tokio::test]
async fn a_failing_waba_does_not_stop_later_wabas_from_polling() {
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
    let (t, ws) = setup(&meta).await;
    // Make the second WABA polling too so the run has two polling targets.
    seed_connection(&t, &ws, WEBHOOK_CONN, WEBHOOK_WABA, "polling").await;

    struct FailOne {
        inner: DbPricingStore,
        fail_waba: String,
    }

    #[async_trait::async_trait]
    impl PricingStore for FailOne {
        async fn covered_until(&self, waba_id: &str, kind: &str) -> Result<Option<i64>, RepoError> {
            self.inner.covered_until(waba_id, kind).await
        }

        async fn apply_poll(
            &self,
            workspace_id: &str,
            waba_id: &str,
            kind: &str,
            through: i64,
            meta_days: &[MetaDayAdd],
            day_adds: &[DayAdd],
        ) -> Result<bool, RepoError> {
            if waba_id == self.fail_waba {
                return Err(RepoError::Storage("fake storage failure".into()));
            }
            self.inner
                .apply_poll(workspace_id, waba_id, kind, through, meta_days, day_adds)
                .await
        }

        async fn meta_days(
            &self,
            workspace_id: &str,
            from: &str,
            to: &str,
        ) -> Result<Vec<MetaReportedDay>, RepoError> {
            self.inner.meta_days(workspace_id, from, to).await
        }
    }

    let book = spend::load_rate_cards(&t.infra).await.unwrap();
    let targets = DbPricingTargets::new(t.db.clone(), t.infra.cipher.clone());
    let graph = GraphPricing::new(t.infra.graph.clone());
    let store = FailOne {
        inner: DbPricingStore::new(t.db.clone()),
        fail_waba: POLLING_WABA.to_owned(),
    };
    let workspaces = DirectoryInfo::new(t.db.clone());
    let ports = PricingPorts {
        targets: &targets,
        graph: &graph,
        store: &store,
        workspaces: &workspaces,
        book: &book,
    };

    let report = poll_pricing(&ports, T0).await.unwrap();
    assert_eq!(report.failed, 1, "{report:?}");
    assert_eq!(report.polled, 1, "{report:?}");

    // The failed WABA did not advance; the later WABA was still polled.
    assert_eq!(
        store
            .covered_until(POLLING_WABA, PRICING_ANALYTICS_KIND)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        store
            .covered_until(WEBHOOK_WABA, PRICING_ANALYTICS_KIND)
            .await
            .unwrap(),
        Some(T0)
    );
    let waba_day = day(&t, &ws, "2026-12-26", "waba", WEBHOOK_WABA, "USD")
        .await
        .unwrap();
    assert_eq!((waba_day.messages, waba_day.micros), (5, 312_500));
}

#[tokio::test]
async fn a_waba_switched_mid_day_does_not_double_write_todays_counters() {
    let switch = T0 + 12 * HOUR;
    let meta = meta_with_wabas(
        vec![
            // Before the switch: already billed by webhook statuses.
            point(
                T0 + HOUR,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                5,
                Some("0.3125"),
            ),
            // After the switch: the first poll window [switch, switch+30m).
            point(
                switch,
                Some("BR"),
                Some("REGULAR"),
                Some("MARKETING"),
                10,
                Some("0.625"),
            ),
        ],
        vec![],
    )
    .await;
    let (t, ws) = setup(&meta).await;
    deliver_for(&t, &ws, POLLING_WABA, "pre-switch", T0 + HOUR, "marketing").await;
    // What disable_webhook writes on the push -> polling handoff.
    DbCoverageWatermarks::new(t.db.clone())
        .polled(POLLING_WABA, DataKind::PricingAnalytics, switch)
        .await
        .unwrap();

    t.clock.set(switch + HALF_HOUR);
    run_poll(&t).await;

    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (total.messages, total.micros),
        (1 + 10, 62_500 + 625_000),
        "the pre-switch point is not re-priced by the poller"
    );
    let meta_days = DbPricingStore::new(t.db.clone())
        .meta_days(&ws, "2026-12-27", "2026-12-27")
        .await
        .unwrap();
    let polling = meta_days
        .iter()
        .find(|d| d.waba_id == POLLING_WABA)
        .unwrap();
    assert_eq!(polling.volume, 10);
    assert_eq!(polling.cost_micros, Some(625_000));
}

#[tokio::test]
async fn unknown_waba_currency_stores_volume_without_mislabeled_cost() {
    let meta = FakeMeta::start().await;
    meta.add_token(
        META_TOKEN,
        FakeToken::read_only(&[POLLING_WABA, WEBHOOK_WABA]),
    );
    meta.add_waba(
        FakeWaba::new(POLLING_WABA, "Polling WABA", "USD").pricing_points(vec![point(
            T0 - HALF_HOUR,
            Some("BR"),
            Some("REGULAR"),
            Some("MARKETING"),
            10,
            Some("0.625"),
        )]),
    );
    meta.add_waba(FakeWaba::new(WEBHOOK_WABA, "Webhook WABA", "USD"));
    let (t, ws) = setup(&meta).await;
    t.db.table::<ConnectedWabaRow>()
        .put(&ConnectedWabaRow {
            connection_id: POLLING_CONN.to_owned(),
            waba_id: POLLING_WABA.to_owned(),
            workspace_id: ws.clone(),
            currency: None,
        })
        .await
        .unwrap();

    run_poll(&t).await;

    let meta_days = DbPricingStore::new(t.db.clone())
        .meta_days(&ws, "2026-12-26", "2026-12-26")
        .await
        .unwrap();
    let polling = meta_days
        .iter()
        .find(|d| d.waba_id == POLLING_WABA)
        .unwrap();
    assert_eq!(polling.volume, 10);
    assert_eq!(
        polling.cost_micros, None,
        "cost without a WABA Meta currency is not mislabeled"
    );
    let total = day(&t, &ws, "2026-12-26", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!((total.messages, total.micros), (10, 625_000));

    let r = t
        .get(
            Some(CUSTOMER),
            "/spend/reconcile?from=2026-12-26&to=2026-12-26",
        )
        .await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    let body = json(&r);
    let row = &body["days"][0];
    assert_eq!(row["state"], "cost_not_returned");
    assert_eq!(row["meta"], json!({ "volume": 10, "cost_micros": null }));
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
