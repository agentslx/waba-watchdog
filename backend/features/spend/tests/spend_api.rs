//! Seam 1: the user Estimated Spend API (`/spend/today`, `/spend/days`,
//! `/spend/breakdown`) after billing messages through delivered status
//! envelopes.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::Request;
use common::{ADMIN, CUSTOMER, CUSTOMER2, T0, TestApp, app, json};
use infra_event_bus::{Envelope, EventHandler};
use infra_runtime::testing::send;
use serde_json::{Value, json};
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::bsp_store::DbBspInvoices;
use spend::data::budget_store::{BusBudgetSignals, DbBudgetThresholds, DbBudgets};
use spend::data::frequency_cap_store::DbFrequencyCapStore;
use spend::data::fx_store::DbFxRates;
use spend::data::pricing_store::DbPricingStore;
use spend::data::repository_impl::DbRateCards;
use spend::data::spend_store::{DbSpendStore, DirectoryInfo};
use spend::domain::entities::rate_card::RateCard;
use spend::domain::repositories::{RateCardRepository, RepoError};
use spend::presentation::event_handlers::OnSpendEvent;
use spend::presentation::lambda_handler::{AppState, router};
use tokio::sync::Notify;

const HOUR: i64 = 3_600;

#[allow(clippy::too_many_arguments)] // test builder: every field of the status under test
fn status(
    waba: &str,
    phone: Option<&str>,
    wamid: &str,
    ts: i64,
    country: Option<&str>,
    category: Option<&str>,
    pricing_type: Option<&str>,
    subtype: Option<&str>,
) -> MessageStatus {
    MessageStatus {
        waba_id: waba.into(),
        phone_number_id: phone.map(Into::into),
        wamid: wamid.into(),
        status: MessageStatusKind::Delivered,
        timestamp: ts,
        recipient_country: country.map(Into::into),
        recipient_hash: None,
        pricing: Some(Pricing {
            pricing_model: None,
            category: category.map(Into::into),
            pricing_type: pricing_type.map(Into::into),
            subtype: subtype.map(Into::into),
            billable: Some(true),
        }),
        errors: vec![],
        template_id: None,
    }
}

async fn deliver(t: &TestApp, ws: &str, id: &str, s: &MessageStatus) {
    let e = Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        s.timestamp,
        s,
    )
    .unwrap()
    .with_id(id)
    .workspace(ws);
    t.deliver(e).await.unwrap();
}

async fn setup() -> (TestApp, String) {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    (t, ws)
}

fn row<'a>(rows: &'a Value, key: &str, value: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r[key] == value)
        .unwrap_or_else(|| panic!("no row with {key}={value}: {rows}"))
}

#[tokio::test]
async fn today_days_and_breakdowns_report_the_estimates() {
    let (t, ws) = setup().await;
    // 1001 / 2001: Brazil marketing (0.0625 USD).
    deliver(
        &t,
        &ws,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    // 1001 / 2002: Brazil utility (0.0068 USD).
    deliver(
        &t,
        &ws,
        "e2",
        &status(
            "1001",
            Some("2002"),
            "w2",
            T0,
            Some("BR"),
            Some("utility"),
            Some("regular"),
            None,
        ),
    )
    .await;
    // 1002 / 2002: India marketing (0.0118 USD).
    deliver(
        &t,
        &ws,
        "e3",
        &status(
            "1002",
            Some("2002"),
            "w3",
            T0,
            Some("IN"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    // Free Service message (inside the 1,000/month tier).
    deliver(
        &t,
        &ws,
        "e4",
        &status(
            "1001",
            Some("2001"),
            "w4",
            T0,
            Some("BR"),
            Some("service"),
            Some("free_customer_service"),
            Some("free_tier"),
        ),
    )
    .await;
    // Unknown country: unpriced, counted.
    deliver(
        &t,
        &ws,
        "e5",
        &status(
            "1001",
            Some("2001"),
            "w5",
            T0,
            None,
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;

    let today = t.get(Some(CUSTOMER), "/spend/today").await;
    assert_eq!(today.status.as_u16(), 200, "{}", today.body);
    let body = json(&today);
    assert_eq!(body["date"], "2026-12-27");
    let totals = body["totals"].as_array().unwrap();
    assert_eq!(totals.len(), 1);
    assert_eq!(
        totals[0],
        json!({
            "currency": "USD",
            "micros": 81_100,
            "messages": 5,
            "free_messages": 1,
            "unpriced_messages": 1,
            "converted": false,
            "rate_date": null,
        })
    );

    let days = t
        .get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-27")
        .await;
    assert_eq!(days.status.as_u16(), 200, "{}", days.body);
    assert_eq!(
        json(&days)["days"],
        json!([{
            "date": "2026-12-27",
            "currency": "USD",
            "micros": 81_100,
            "messages": 5,
            "free_messages": 1,
            "unpriced_messages": 1,
            "converted": false,
            "rate_date": null,
        }])
    );

    let waba = t
        .get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=waba",
        )
        .await;
    assert_eq!(waba.status.as_u16(), 200, "{}", waba.body);
    let waba = json(&waba);
    assert_eq!(waba["dimension"], "waba");
    assert_eq!(waba["rows"].as_array().unwrap().len(), 2);
    let a = row(&waba["rows"], "value", "1001");
    assert_eq!(
        (
            a["micros"].as_i64(),
            a["messages"].as_i64(),
            a["free_messages"].as_i64(),
            a["unpriced_messages"].as_i64()
        ),
        (Some(69_300), Some(4), Some(1), Some(1))
    );
    let b = row(&waba["rows"], "value", "1002");
    assert_eq!(
        (b["micros"].as_i64(), b["messages"].as_i64()),
        (Some(11_800), Some(1))
    );

    let phone = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=phone",
        )
        .await,
    );
    assert_eq!(phone["rows"].as_array().unwrap().len(), 2);
    assert_eq!(row(&phone["rows"], "value", "2001")["micros"], 62_500);
    assert_eq!(row(&phone["rows"], "value", "2002")["micros"], 18_600);

    let market = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=market",
        )
        .await,
    );
    assert_eq!(row(&market["rows"], "value", "Brazil")["micros"], 69_300);
    assert_eq!(row(&market["rows"], "value", "India")["micros"], 11_800);
    let unknown = row(&market["rows"], "value", "unknown");
    assert_eq!(
        (
            unknown["micros"].as_i64(),
            unknown["unpriced_messages"].as_i64()
        ),
        (Some(0), Some(1))
    );

    let category = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=category",
        )
        .await,
    );
    assert_eq!(
        row(&category["rows"], "value", "marketing")["micros"],
        74_300
    );
    assert_eq!(row(&category["rows"], "value", "utility")["micros"], 6_800);
    let service = row(&category["rows"], "value", "service");
    assert_eq!(
        (
            service["micros"].as_i64(),
            service["free_messages"].as_i64()
        ),
        (Some(0), Some(1))
    );
}

#[tokio::test]
async fn totals_are_split_per_currency() {
    let (t, ws) = setup().await;
    let csv = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.07,0.008,0.008,\n\
Other,*,EUR,0.05,0.0077,0.0213,\n";
    let r = t
        .post(
            Some(ADMIN),
            "/spend/admin/rate-cards",
            &json!({ "effective_from": "2026-10-01", "csv": csv }),
        )
        .await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);

    deliver(
        &t,
        &ws,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    deliver(
        &t,
        &ws,
        "e2",
        &status(
            "1001",
            Some("2001"),
            "w2",
            T0,
            Some("KR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;

    let today = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    let totals = today["totals"].as_array().unwrap();
    assert_eq!(totals.len(), 2, "{today}");
    assert_eq!(row(&today["totals"], "currency", "USD")["micros"], 70_000);
    assert_eq!(row(&today["totals"], "currency", "EUR")["micros"], 50_000);

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-27")
            .await,
    );
    assert_eq!(days["days"].as_array().unwrap().len(), 2);
    assert_eq!(row(&days["days"], "currency", "USD")["micros"], 70_000);
    assert_eq!(row(&days["days"], "currency", "EUR")["micros"], 50_000);

    let market = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=market",
        )
        .await,
    );
    let brazil = row(&market["rows"], "value", "Brazil");
    assert_eq!(
        (brazil["currency"].as_str(), brazil["micros"].as_i64()),
        (Some("USD"), Some(70_000))
    );
    let other = row(&market["rows"], "value", "Other");
    assert_eq!(
        (other["currency"].as_str(), other["micros"].as_i64()),
        (Some("EUR"), Some(50_000))
    );
}

#[tokio::test]
async fn today_uses_the_workspace_local_date() {
    let (t, ws) = setup().await;
    t.set_workspace(CUSTOMER, "Asia/Kolkata", "USD").await;
    // 2026-12-27T19:00:00Z = 2026-12-28 00:30 in Asia/Kolkata.
    let ts = T0 + 19 * HOUR;
    t.clock.set(ts);
    deliver(
        &t,
        &ws,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            ts,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;

    let today = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(today["date"], "2026-12-28");
    assert_eq!(today["totals"][0]["micros"], 62_500);

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-28")
            .await,
    );
    assert_eq!(
        days["days"],
        json!([{
            "date": "2026-12-28",
            "currency": "USD",
            "micros": 62_500,
            "messages": 1,
            "free_messages": 0,
            "unpriced_messages": 0,
            "converted": false,
            "rate_date": null,
        }])
    );
    let breakdown = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-28&dimension=waba",
        )
        .await,
    );
    assert_eq!(breakdown["rows"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn days_over_a_range_returns_only_day_totals() {
    let (t, ws) = setup().await;
    deliver(
        &t,
        &ws,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    deliver(
        &t,
        &ws,
        "e2",
        &status(
            "1001",
            Some("2001"),
            "w2",
            T0 + 86_400,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-29")
            .await,
    );
    let rows = days["days"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{days}");
    assert_eq!(rows[0]["date"], "2026-12-27");
    assert_eq!(rows[0]["micros"], 62_500);
    assert_eq!(rows[1]["date"], "2026-12-28");
    assert_eq!(rows[1]["micros"], 62_500);
}

#[tokio::test]
async fn an_upload_is_used_by_the_next_event() {
    let (t, ws) = setup().await;
    let csv = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.07,0.008,0.008,\n";
    deliver(
        &t,
        &ws,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    let before = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(before["totals"][0]["micros"], 62_500);

    let r = t
        .post(
            Some(ADMIN),
            "/spend/admin/rate-cards",
            &json!({ "effective_from": "2026-10-01", "csv": csv }),
        )
        .await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);

    deliver(
        &t,
        &ws,
        "e2",
        &status(
            "1001",
            Some("2001"),
            "w2",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;
    let after = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(after["totals"][0]["micros"], 132_500);
}

/// Wraps the real repository and pauses the first `all()` call after it has
/// taken its snapshot. This makes the upload-during-cache-fill race
/// deterministic without sleeps.
struct RacingRepo {
    inner: DbRateCards,
    block_first_all: AtomicBool,
    started: Notify,
    release: Notify,
}

#[async_trait]
impl RateCardRepository for RacingRepo {
    async fn all(&self) -> Result<Vec<RateCard>, RepoError> {
        let snapshot = self.inner.all().await?;
        if self.block_first_all.swap(false, Ordering::SeqCst) {
            self.started.notify_one();
            self.release.notified().await;
        }
        Ok(snapshot)
    }

    async fn add(&self, card: &RateCard) -> Result<(), RepoError> {
        self.inner.add(card).await
    }
}

#[tokio::test]
async fn an_upload_during_a_cache_fill_is_used_by_that_event() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    let racing = Arc::new(RacingRepo {
        inner: DbRateCards::new(t.db.clone()),
        block_first_all: AtomicBool::new(true),
        started: Notify::new(),
        release: Notify::new(),
    });
    let state = AppState {
        rate_cards: racing.clone(),
        spend: Arc::new(DbSpendStore::new(t.db.clone())),
        bsp: Arc::new(DbBspInvoices::new(t.db.clone())),
        fx: Arc::new(DbFxRates::new(t.db.clone())),
        pricing: Arc::new(DbPricingStore::new(t.db.clone())),
        workspaces: Arc::new(DirectoryInfo::new(t.db.clone())),
        budgets: Arc::new(DbBudgets::new(t.db.clone())),
        budget_thresholds: Arc::new(DbBudgetThresholds::new(t.db.clone())),
        budget_signals: Arc::new(BusBudgetSignals::new(t.infra.bus.clone())),
        flags: t.infra.flags.clone(),
        frequency_cap: Arc::new(DbFrequencyCapStore::new(t.db.clone())),
        bus: t.infra.bus.clone(),
        clock: t.infra.clock.clone(),
        verifier: t.infra.verifier.clone(),
        book_cache: Default::default(),
    };
    let router = router(state.clone());
    let events = OnSpendEvent {
        state: state.clone(),
    };

    let event_status = status(
        "1001",
        Some("2001"),
        "w1",
        T0,
        Some("BR"),
        Some("marketing"),
        Some("regular"),
        None,
    );
    let envelope = Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        event_status.timestamp,
        &event_status,
    )
    .unwrap()
    .with_id("race-1")
    .workspace(&ws);
    let handle = tokio::spawn(async move { events.handle(envelope).await });

    // The event misses the cache and pauses inside `load_book` with the
    // pre-upload snapshot.
    racing.started.notified().await;
    let csv = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.07,0.008,0.008,\n";
    let body = json!({ "effective_from": "2026-10-01", "csv": csv }).to_string();
    let upload = Request::post("/spend/admin/rate-cards")
        .header("authorization", format!("Bearer {ADMIN}"))
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let upload = send(router.clone(), upload).await;
    assert_eq!(upload.status.as_u16(), 201, "{}", upload.body);

    // Let the paused cache fill return its old snapshot. The generation check
    // must discard it and reload the uploaded rate card before billing.
    racing.release.notify_one();
    handle.await.unwrap().unwrap();

    let today = Request::get("/spend/today")
        .header("authorization", format!("Bearer {CUSTOMER}"))
        .body(Body::empty())
        .unwrap();
    let today = send(router, today).await;
    assert_eq!(today.status.as_u16(), 200, "{}", today.body);
    assert_eq!(json(&today)["totals"][0]["micros"], 70_000);
}

#[tokio::test]
async fn spend_routes_need_a_token() {
    let t = app();
    for uri in [
        "/spend/today",
        "/spend/days?from=2026-12-27&to=2026-12-27",
        "/spend/breakdown?date=2026-12-27&dimension=waba",
    ] {
        let r = t.get(None, uri).await;
        assert_eq!(r.status.as_u16(), 401, "{uri}: {}", r.body);
        assert_eq!(json(&r)["code"], "unauthorized");
    }
}

#[tokio::test]
async fn another_workspace_is_invisible_and_an_empty_workspace_is_zero() {
    let (t, ws1) = setup().await;
    let ws2 = t.sign_up_as(CUSTOMER2).await;
    deliver(
        &t,
        &ws1,
        "e1",
        &status(
            "1001",
            Some("2001"),
            "w1",
            T0,
            Some("BR"),
            Some("marketing"),
            Some("regular"),
            None,
        ),
    )
    .await;

    let today2 = t.get(Some(CUSTOMER2), "/spend/today").await;
    assert_eq!(today2.status.as_u16(), 200, "{}", today2.body);
    let b = json(&today2);
    assert_eq!(b["date"], "2026-12-27");
    assert_eq!(
        b["totals"],
        json!([{
            "currency": "USD",
            "micros": 0,
            "messages": 0,
            "free_messages": 0,
            "unpriced_messages": 0,
            "converted": false,
            "rate_date": null,
        }])
    );
    assert_eq!(
        json(
            &t.get(Some(CUSTOMER2), "/spend/days?from=2026-12-27&to=2026-12-27")
                .await
        )["days"],
        json!([])
    );
    assert_eq!(
        json(
            &t.get(
                Some(CUSTOMER2),
                "/spend/breakdown?date=2026-12-27&dimension=waba"
            )
            .await
        )["rows"],
        json!([])
    );

    // The first Workspace sees its own data only.
    let today1 = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(today1["totals"][0]["micros"], 62_500);
    assert_ne!(ws1, ws2);
}

#[tokio::test]
async fn invalid_queries_are_rejected() {
    let (_t, _ws) = setup().await;
    let t = _t;
    for uri in [
        "/spend/days",
        "/spend/days?from=2026-12-27",
        "/spend/days?from=bad-date&to=2026-12-27",
        "/spend/days?from=2026-12-28&to=2026-12-27",
        "/spend/days?from=2025-01-01&to=2027-01-01",
        "/spend/breakdown",
        "/spend/breakdown?date=2026-12-27",
        "/spend/breakdown?date=2026-12-27&dimension=nope",
        "/spend/breakdown?date=bad&dimension=waba",
    ] {
        let r = t.get(Some(CUSTOMER), uri).await;
        assert_eq!(r.status.as_u16(), 400, "{uri}: {}", r.body);
        assert_eq!(json(&r)["code"], "invalid_query", "{uri}");
    }
}
