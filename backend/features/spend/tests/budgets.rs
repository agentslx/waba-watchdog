//! Seam 1: Budgets (ticket 32): the Budget settings API, evaluation after
//! webhook spend counter writes, 80%/100% Alert signals once per local day,
//! time zones (+5:30 included), the Workspace cap and the WABA Budget both
//! evaluated per write (with isolation), and FX conversion (with the
//! honest missing-rate context).

mod common;

use common::{CUSTOMER, CUSTOMER2, T0, TestApp, app, json};
use infra_clock::Clock;
use infra_db::Query;
use infra_event_bus::Envelope;
use serde_json::{Value, json};
use shared_entities::budget::{self, BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::budget_store::BudgetFiredRow;
use spend::data::fx_store::DbFxRates;
use spend::data::pricing_targets::ConnectedWabaRow;
use spend::data::spend_store::SpendDayRow;
use spend::domain::entities::fx::FxRate;
use spend::domain::repositories::FxRateRepository;
use std::sync::atomic::{AtomicUsize, Ordering};

const MIN: i64 = 60;
const HOUR: i64 = 3_600;
/// One Brazil Marketing message: 0.0625 USD = 62,500 micros.
const MESSAGE_MICROS: i64 = 62_500;
/// A 1.00 USD daily Budget.
const ONE_USD: i64 = 1_000_000;

fn status(waba: &str, wamid: &str, ts: i64) -> MessageStatus {
    MessageStatus {
        waba_id: waba.into(),
        phone_number_id: Some("2001".into()),
        wamid: wamid.into(),
        status: MessageStatusKind::Delivered,
        timestamp: ts,
        recipient_country: Some("BR".into()),
        recipient_hash: None,
        pricing: Some(Pricing {
            pricing_model: None,
            category: Some("marketing".into()),
            pricing_type: Some("regular".into()),
            subtype: None,
            billable: Some(true),
        }),
        template_id: None,
        errors: vec![],
    }
}

static SEQ: AtomicUsize = AtomicUsize::new(0);

async fn deliver(t: &TestApp, ws: &str, waba: &str, n: usize) {
    let now = t.clock.now();
    for _ in 0..n {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let wamid = format!("w-{waba}-{now}-{seq}");
        let s = status(waba, &wamid, now + (seq % 60) as i64);
        let e = Envelope::new(
            observation::event_types::MESSAGE_STATUS,
            observation::VERSION,
            s.timestamp,
            &s,
        )
        .unwrap()
        .with_id(wamid.clone())
        .workspace(ws);
        t.deliver(e).await.unwrap();
    }
}

fn budget_events(t: &TestApp) -> Vec<BudgetThresholdReached> {
    t.bus
        .published_of(budget::event_types::BUDGET_THRESHOLD_REACHED)
        .into_iter()
        .map(|e| e.decode::<BudgetThresholdReached>().unwrap())
        .collect()
}

async fn set_budget(t: &TestApp, body: Value) -> Value {
    let r = t.put(Some(CUSTOMER), "/spend/budgets", &body).await;
    assert_eq!(r.status.as_u16(), 200, "{}", r.body);
    json(&r)
}

#[tokio::test]
async fn budget_settings_api_sets_lists_and_clears_workspace_and_waba_budgets() {
    let t = app();
    let ws = t.sign_up().await;
    // A connected WABA in the read model (name shown in the settings UI).
    t.db.table::<ConnectedWabaRow>()
        .put(&ConnectedWabaRow {
            connection_id: "conn-1".into(),
            waba_id: "1001".into(),
            workspace_id: ws.clone(),
            name: Some("Acme Support".into()),
            currency: Some("USD".into()),
        })
        .await
        .unwrap();

    let empty = json(&t.get(Some(CUSTOMER), "/spend/budgets").await);
    assert_eq!(
        empty,
        json!({
            "currency": "USD",
            "workspace_budget_micros": null,
            "wabas": [{"waba_id": "1001", "name": "Acme Support", "budget_micros": null}],
            "can_edit": true,
        })
    );

    let saved = set_budget(&t, json!({"scope": "workspace", "amount_micros": ONE_USD})).await;
    assert_eq!(saved["workspace_budget_micros"], ONE_USD);
    let saved = set_budget(
        &t,
        json!({"scope": "waba", "waba_id": "1001", "amount_micros": 2 * ONE_USD}),
    )
    .await;
    assert_eq!(saved["wabas"][0]["budget_micros"], 2 * ONE_USD);
    // A WABA that is no longer connected still shows its stored Budget so it
    // can be removed.
    let saved = set_budget(
        &t,
        json!({"scope": "waba", "waba_id": "1002", "amount_micros": ONE_USD}),
    )
    .await;
    assert_eq!(saved["wabas"].as_array().unwrap().len(), 2);

    // Validation.
    for (body, code) in [
        (
            json!({"scope": "workspace", "amount_micros": 0}),
            "invalid_budget_amount",
        ),
        (
            json!({"scope": "workspace", "amount_micros": -5}),
            "invalid_budget_amount",
        ),
        (
            json!({"scope": "waba", "amount_micros": ONE_USD}),
            "invalid_waba",
        ),
        (
            json!({"scope": "waba", "waba_id": "bad id", "amount_micros": ONE_USD}),
            "invalid_waba",
        ),
        (
            json!({"scope": "workspace", "waba_id": "1001", "amount_micros": ONE_USD}),
            "invalid_budget_scope",
        ),
        (
            json!({"scope": "planet", "amount_micros": ONE_USD}),
            "invalid_budget_scope",
        ),
    ] {
        let r = t.put(Some(CUSTOMER), "/spend/budgets", &body).await;
        assert_eq!(r.status.as_u16(), 422, "{body}: {}", r.body);
        assert_eq!(json(&r)["code"], code, "{body}");
    }

    // Clear the Workspace Budget and one WABA Budget.
    let cleared = set_budget(&t, json!({"scope": "workspace", "amount_micros": null})).await;
    assert_eq!(cleared["workspace_budget_micros"], Value::Null);
    let cleared = set_budget(
        &t,
        json!({"scope": "waba", "waba_id": "1002", "amount_micros": null}),
    )
    .await;
    assert_eq!(cleared["wabas"].as_array().unwrap().len(), 1);
    assert_eq!(cleared["wabas"][0]["budget_micros"], 2 * ONE_USD);

    // A signed-in user without a Workspace gets 404.
    let r = t.get(Some(CUSTOMER2), "/spend/budgets").await;
    assert_eq!(r.status.as_u16(), 404);
    // Another Workspace sees none of it.
    t.sign_up_as(CUSTOMER2).await;
    let other = json(&t.get(Some(CUSTOMER2), "/spend/budgets").await);
    assert_eq!(other["workspace_budget_micros"], Value::Null);
    assert_eq!(other["wabas"], json!([]));
}

#[tokio::test]
async fn warning_and_exceeded_fire_once_per_day_and_never_below_80_percent() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    set_budget(&t, json!({"scope": "workspace", "amount_micros": ONE_USD})).await;

    // 12 messages = 750,000 micros (75%): no Alert.
    deliver(&t, &ws, "1001", 12).await;
    assert!(budget_events(&t).is_empty());

    // 13th message = 812,500 (81.25%): warning fires once.
    deliver(&t, &ws, "1001", 1).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 1, "{events:?}");
    let warning = &events[0];
    assert_eq!(warning.workspace_id, ws);
    assert_eq!(warning.local_date, "2026-12-27");
    assert_eq!(warning.scope, BudgetScope::Workspace);
    assert_eq!(warning.waba_id, None);
    assert_eq!(warning.threshold, BudgetThresholdLevel::Warning);
    assert_eq!(warning.threshold_percent, 80);
    assert_eq!(warning.budget_micros, ONE_USD);
    assert_eq!(warning.spent_micros, 13 * MESSAGE_MICROS);
    assert_eq!(warning.budget_currency, "USD");
    assert!(!warning.conversion_missing);
    assert_eq!(warning.detected_at, T0);

    // 14th and 15th: still the same warning, no second signal.
    deliver(&t, &ws, "1001", 2).await;
    assert_eq!(budget_events(&t).len(), 1);

    // 16th message = 1,000,000: exceeded fires once.
    deliver(&t, &ws, "1001", 1).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 2, "{events:?}");
    let exceeded = &events[1];
    assert_eq!(exceeded.threshold, BudgetThresholdLevel::Exceeded);
    assert_eq!(exceeded.threshold_percent, 100);
    assert_eq!(exceeded.spent_micros, ONE_USD);
    assert_ne!(warning.event_id(), exceeded.event_id());

    // 17th: both markers exist; nothing else fires.
    deliver(&t, &ws, "1001", 1).await;
    assert_eq!(budget_events(&t).len(), 2);
    let fired =
        t.db.table::<BudgetFiredRow>()
            .query(Query::partition(&ws).limit(10))
            .await
            .unwrap()
            .items;
    assert_eq!(fired.len(), 2, "{fired:?}");
    let total =
        t.db.table::<SpendDayRow>()
            .get(&SpendDayRow::key_of(&ws, "2026-12-27", "total", "", "USD"))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(total.micros, 17 * MESSAGE_MICROS);
}

#[tokio::test]
async fn the_budget_day_follows_the_workspace_time_zone_including_plus_5_30() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    t.set_workspace(CUSTOMER, "Asia/Kolkata", "USD").await;
    set_budget(&t, json!({"scope": "workspace", "amount_micros": ONE_USD})).await;

    // 2026-12-27 18:20 UTC = 2026-12-27 23:50 in Asia/Kolkata (+5:30).
    t.clock.set(T0 + 18 * HOUR + 20 * MIN);
    deliver(&t, &ws, "1001", 13).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].local_date, "2026-12-27");
    assert_eq!(events[0].threshold, BudgetThresholdLevel::Warning);

    // 20 minutes later it is 2026-12-28 00:10 in Asia/Kolkata (still
    // 2026-12-27 in UTC): a new local day with a fresh Budget day.
    t.clock.advance(20 * MIN);
    deliver(&t, &ws, "1001", 12).await;
    assert_eq!(budget_events(&t).len(), 1, "below 80% on the new day");
    deliver(&t, &ws, "1001", 1).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[1].local_date, "2026-12-28");
    assert_eq!(events[1].threshold, BudgetThresholdLevel::Warning);

    // The first day's markers stay per local date.
    let day1 =
        t.db.table::<BudgetFiredRow>()
            .get(&BudgetFiredRow::key_of(
                &ws,
                "2026-12-27",
                BudgetScope::Workspace,
                None,
                BudgetThresholdLevel::Warning,
            ))
            .await
            .unwrap();
    let day2 =
        t.db.table::<BudgetFiredRow>()
            .get(&BudgetFiredRow::key_of(
                &ws,
                "2026-12-28",
                BudgetScope::Workspace,
                None,
                BudgetThresholdLevel::Warning,
            ))
            .await
            .unwrap();
    assert!(day1.is_some());
    assert!(day2.is_some());
}

#[tokio::test]
async fn both_budgets_are_evaluated_on_every_write_and_scopes_are_isolated() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    set_budget(&t, json!({"scope": "workspace", "amount_micros": ONE_USD})).await;
    set_budget(
        &t,
        json!({"scope": "waba", "waba_id": "1001", "amount_micros": 2 * ONE_USD}),
    )
    .await;

    // WABA 1001 writes: its own 2.00 Budget is far away (41%), but the
    // Workspace total (812,500) crosses 80% of the Workspace Budget, so the
    // Workspace warning fires even though 1001 has its own Budget.
    deliver(&t, &ws, "1001", 13).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].scope, BudgetScope::Workspace);
    assert_eq!(events[0].waba_id, None);
    assert_eq!(events[0].threshold, BudgetThresholdLevel::Warning);
    assert_eq!(events[0].spent_micros, 13 * MESSAGE_MICROS);

    // WABA 1002 has no Budget of its own; its writes still count against
    // the Workspace total, which reaches 1.00: exceeded fires once.
    deliver(&t, &ws, "1002", 3).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 2, "{events:?}");
    let exceeded = &events[1];
    assert_eq!(exceeded.scope, BudgetScope::Workspace);
    assert_eq!(exceeded.threshold, BudgetThresholdLevel::Exceeded);
    assert_eq!(exceeded.spent_micros, ONE_USD);

    // More 1002 writes: both Workspace markers exist, nothing else fires.
    deliver(&t, &ws, "1002", 10).await;
    assert_eq!(budget_events(&t).len(), 2);

    // WABA 1001 reaches 80% of its own 2.00 Budget (1,600,000) at 26
    // messages: only its WABA Alert fires (per-WABA isolation), the
    // Workspace markers are untouched.
    deliver(&t, &ws, "1001", 13).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 3, "{events:?}");
    let waba_event = &events[2];
    assert_eq!(waba_event.scope, BudgetScope::Waba);
    assert_eq!(waba_event.waba_id.as_deref(), Some("1001"));
    assert_eq!(waba_event.threshold, BudgetThresholdLevel::Warning);
    assert_eq!(waba_event.budget_micros, 2 * ONE_USD);
    assert_eq!(waba_event.spent_micros, 26 * MESSAGE_MICROS);
}

#[tokio::test]
async fn the_workspace_budget_still_fires_when_every_waba_has_its_own_budget() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    // Every WABA has its own generous Budget; the Workspace Budget is a cap
    // on the total and must not become dead.
    set_budget(&t, json!({"scope": "workspace", "amount_micros": ONE_USD})).await;
    for waba in ["1001", "1002"] {
        set_budget(
            &t,
            json!({"scope": "waba", "waba_id": waba, "amount_micros": 5 * ONE_USD}),
        )
        .await;
    }

    // 13 messages on 1001 (16% of its own Budget): the Workspace total
    // (812,500) crosses 80% of 1.00, so the Workspace warning fires.
    deliver(&t, &ws, "1001", 13).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].scope, BudgetScope::Workspace);
    assert_eq!(events[0].waba_id, None);
    assert_eq!(events[0].threshold, BudgetThresholdLevel::Warning);
    assert_eq!(events[0].spent_micros, 13 * MESSAGE_MICROS);

    // 3 more on 1002: the Workspace total reaches 1.00 and exceeded fires;
    // no WABA Alert ever fired.
    deliver(&t, &ws, "1002", 3).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[1].threshold, BudgetThresholdLevel::Exceeded);
    assert_eq!(events[1].spent_micros, ONE_USD);
    assert!(
        events
            .iter()
            .all(|e| e.scope == BudgetScope::Workspace && e.waba_id.is_none())
    );
}

#[tokio::test]
async fn spend_is_converted_into_the_workspace_currency_before_the_budget_check() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    // 1 EUR = 1.25 USD: 62,500 USD = 50,000 EUR.
    DbFxRates::new(t.db.clone())
        .add(&FxRate {
            date: "2026-12-27".into(),
            rates: [("USD".to_owned(), "1.25".to_owned())].into(),
        })
        .await
        .unwrap();
    // Budget 0.06 EUR = 60,000 micros; 80% = 48,000; 100% = 60,000.
    set_budget(&t, json!({"scope": "workspace", "amount_micros": 60_000})).await;
    deliver(&t, &ws, "1001", 1).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].threshold, BudgetThresholdLevel::Warning);
    assert_eq!(events[0].spent_micros, 50_000);
    assert_eq!(events[0].budget_currency, "EUR");
    assert!(!events[0].conversion_missing);
}

#[tokio::test]
async fn without_an_fx_rate_spend_is_evaluated_unconverted_and_the_alert_says_so() {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    // No FX rate stored: 62,500 USD is evaluated as 62,500 against the
    // 60,000 EUR Budget and the signal carries `conversion_missing`.
    set_budget(&t, json!({"scope": "workspace", "amount_micros": 60_000})).await;
    deliver(&t, &ws, "1001", 1).await;
    let events = budget_events(&t);
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events.iter().all(|e| e.conversion_missing));
    assert!(events.iter().all(|e| e.spent_micros == 62_500));
    assert_eq!(events[0].threshold, BudgetThresholdLevel::Warning);
    assert_eq!(events[1].threshold, BudgetThresholdLevel::Exceeded);
}
