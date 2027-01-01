//! Seam 1: Workspace Currency conversion at read time with fixed stored exactly
//! rates, and the daily FX job storing today's rates once.

mod common;

use std::collections::BTreeMap;

use common::{CUSTOMER, T0, TestApp, app, json};
use infra_event_bus::Envelope;
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use serde_json::{Value, json};
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::fx_store::DbFxRates;
use spend::data::spend_store::DbSpendStore;
use spend::domain::entities::fx::FxRate;
use spend::domain::repositories::{FxRateRepository, SpendStore};

const DAY: i64 = 86_400;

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

fn marketing(waba: &str, phone: &str, wamid: &str, ts: i64, country: &str) -> MessageStatus {
    status(
        waba,
        Some(phone),
        wamid,
        ts,
        Some(country),
        Some("marketing"),
        Some("regular"),
        None,
    )
}

async fn seed_rate(t: &TestApp, date: &str, rates: &[(&str, &str)]) {
    let map: BTreeMap<String, String> = rates
        .iter()
        .map(|(code, rate)| ((*code).to_owned(), (*rate).to_owned()))
        .collect();
    let added = DbFxRates::new(t.db.clone())
        .add(&FxRate {
            date: date.to_owned(),
            rates: map,
        })
        .await
        .unwrap();
    assert!(added, "FX rate for {date} was not stored");
}

fn row<'a>(rows: &'a Value, key: &str, value: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r[key] == value)
        .unwrap_or_else(|| panic!("no row with {key}={value}: {rows}"))
}

fn lambda(t: &TestApp) -> App {
    App::new("spend", t.router())
        .on_events(t.events())
        .on_schedule(spend::jobs(&t.infra))
}

#[tokio::test]
async fn fixed_rates_convert_today_days_and_breakdown_into_the_workspace_currency() {
    let (t, ws) = setup().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    // 62,500 USD (Brazil marketing) + 11,800 USD (India marketing).
    deliver(&t, &ws, "e1", &marketing("1001", "2001", "w1", T0, "BR")).await;
    deliver(&t, &ws, "e2", &marketing("1002", "2002", "w2", T0, "IN")).await;
    // 1 EUR = 1.25 USD.
    seed_rate(&t, "2026-12-27", &[("USD", "1.25")]).await;

    let today = t.get(Some(CUSTOMER), "/spend/today").await;
    assert_eq!(today.status.as_u16(), 200, "{}", today.body);
    let today = json(&today);
    assert_eq!(today["date"], "2026-12-27");
    assert_eq!(
        today["totals"],
        json!([{
            "currency": "EUR",
            "micros": 59_440,
            "messages": 2,
            "free_messages": 0,
            "unpriced_messages": 0,
            "converted": true,
            "rate_date": "2026-12-27",
        }])
    );

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-27")
            .await,
    );
    assert_eq!(
        days["days"],
        json!([{
            "date": "2026-12-27",
            "currency": "EUR",
            "micros": 59_440,
            "messages": 2,
            "free_messages": 0,
            "unpriced_messages": 0,
            "converted": true,
            "rate_date": "2026-12-27",
        }])
    );

    let waba = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=waba",
        )
        .await,
    );
    let first = row(&waba["rows"], "value", "1001");
    assert_eq!(
        first,
        &json!({
            "value": "1001",
            "currency": "EUR",
            "micros": 50_000,
            "messages": 1,
            "free_messages": 0,
            "unpriced_messages": 0,
            "converted": true,
            "rate_date": "2026-12-27",
        })
    );
    let second = row(&waba["rows"], "value", "1002");
    assert_eq!(second["currency"], "EUR");
    assert_eq!(second["micros"], 9_440);
    assert_eq!(second["converted"], true);
    assert_eq!(second["rate_date"], "2026-12-27");

    // Storage keeps the original currency: only the response converts.
    let stored = DbSpendStore::new(t.db.clone())
        .day_totals(&ws, "2026-12-27", "2026-12-27")
        .await
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].currency, "USD");
    assert_eq!(stored[0].micros, 74_300);
}

#[tokio::test]
async fn without_a_rate_rows_stay_in_their_original_currency() {
    let (t, ws) = setup().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    deliver(&t, &ws, "e1", &marketing("1001", "2001", "w1", T0, "BR")).await;

    let today = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(today["totals"][0]["currency"], "USD");
    assert_eq!(today["totals"][0]["micros"], 62_500);
    assert_eq!(today["totals"][0]["converted"], false);
    assert_eq!(today["totals"][0]["rate_date"], Value::Null);

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-27")
            .await,
    );
    assert_eq!(days["days"][0]["currency"], "USD");
    assert_eq!(days["days"][0]["micros"], 62_500);
    assert_eq!(days["days"][0]["converted"], false);
    assert_eq!(days["days"][0]["rate_date"], Value::Null);

    let breakdown = json(
        &t.get(
            Some(CUSTOMER),
            "/spend/breakdown?date=2026-12-27&dimension=waba",
        )
        .await,
    );
    assert_eq!(breakdown["rows"][0]["currency"], "USD");
    assert_eq!(breakdown["rows"][0]["micros"], 62_500);
    assert_eq!(breakdown["rows"][0]["converted"], false);
    assert_eq!(breakdown["rows"][0]["rate_date"], Value::Null);
}

#[tokio::test]
async fn a_missing_day_uses_the_latest_earlier_rate() {
    let (t, ws) = setup().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    deliver(&t, &ws, "e1", &marketing("1001", "2001", "w1", T0, "BR")).await;
    deliver(
        &t,
        &ws,
        "e2",
        &marketing("1001", "2001", "w2", T0 + DAY, "BR"),
    )
    .await;
    seed_rate(&t, "2026-12-27", &[("USD", "1.25")]).await;
    // Later rate must not be used for an earlier day.
    seed_rate(&t, "2026-12-29", &[("USD", "2.0")]).await;

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-28")
            .await,
    );
    let rows = days["days"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{days}");
    assert_eq!(rows[0]["date"], "2026-12-27");
    assert_eq!(rows[0]["micros"], 50_000);
    assert_eq!(rows[0]["currency"], "EUR");
    assert_eq!(rows[0]["converted"], true);
    assert_eq!(rows[0]["rate_date"], "2026-12-27");
    assert_eq!(rows[1]["date"], "2026-12-28");
    assert_eq!(rows[1]["micros"], 50_000);
    assert_eq!(rows[1]["currency"], "EUR");
    assert_eq!(rows[1]["converted"], true);
    assert_eq!(rows[1]["rate_date"], "2026-12-27");
}

#[tokio::test]
async fn daily_fx_job_stores_todays_rates_once() {
    let t = app();
    let repo = DbFxRates::new(t.db.clone());
    t.fx.set_rates("2026-12-27", &[("USD", "1.10"), ("GBP", "0.85")]);
    invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB))
        .await
        .unwrap();

    let stored = repo
        .rate_on("2026-12-27")
        .await
        .unwrap()
        .expect("rate row stored");
    assert_eq!(stored.date, "2026-12-27");
    assert_eq!(stored.rates.get("USD").map(String::as_str), Some("1.10"));
    assert_eq!(stored.rates.get("GBP").map(String::as_str), Some("0.85"));
    assert_eq!(t.fx.calls(), vec!["2026-12-27"]);

    // Running again the same day skips the source.
    invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB))
        .await
        .unwrap();
    assert_eq!(t.fx.calls(), vec!["2026-12-27"]);

    // The next day fetches and stores its own row.
    t.clock.advance(DAY);
    t.fx.set_rates("2026-12-28", &[("USD", "1.11")]);
    invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB))
        .await
        .unwrap();
    let next = repo
        .rate_on("2026-12-28")
        .await
        .unwrap()
        .expect("next rate row stored");
    assert_eq!(next.rates.get("USD").map(String::as_str), Some("1.11"));
    assert_eq!(t.fx.calls(), vec!["2026-12-27", "2026-12-28"]);
}

#[tokio::test]
async fn weekend_fx_answer_is_stored_under_its_source_date_and_reads_report_it() {
    let (t, ws) = setup().await;
    t.set_workspace(CUSTOMER, "UTC", "EUR").await;
    deliver(&t, &ws, "e1", &marketing("1001", "2001", "w1", T0, "BR")).await;
    // T0 is Sunday 2026-12-27; the source answers Friday 2026-12-25.
    t.fx.set_rates_with_source_date("2026-12-27", "2026-12-25", &[("USD", "1.25")]);
    invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB))
        .await
        .unwrap();

    let repo = DbFxRates::new(t.db.clone());
    assert!(repo.rate_on("2026-12-27").await.unwrap().is_none());
    let stored = repo
        .rate_on("2026-12-25")
        .await
        .unwrap()
        .expect("stored under the source date");
    assert_eq!(stored.date, "2026-12-25");

    let today = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(today["totals"][0]["currency"], "EUR");
    assert_eq!(today["totals"][0]["micros"], 50_000);
    assert_eq!(today["totals"][0]["converted"], true);
    assert_eq!(today["totals"][0]["rate_date"], "2026-12-25");

    let days = json(
        &t.get(Some(CUSTOMER), "/spend/days?from=2026-12-27&to=2026-12-27")
            .await,
    );
    assert_eq!(days["days"][0]["micros"], 50_000);
    assert_eq!(days["days"][0]["converted"], true);
    assert_eq!(days["days"][0]["rate_date"], "2026-12-25");
}

#[tokio::test]
async fn daily_fx_job_failure_fails_the_run_and_retry_stores_rates() {
    let t = app();
    let repo = DbFxRates::new(t.db.clone());
    t.fx.set_rates("2026-12-27", &[("USD", "1.10")]);
    t.fx.fail_next(1);

    let failed = invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB)).await;
    let message = failed
        .expect_err("source failure must fail the invocation")
        .to_string();
    assert!(message.contains("source unavailable"), "{message}");
    assert!(repo.rate_on("2026-12-27").await.unwrap().is_none());
    assert_eq!(t.fx.calls(), vec!["2026-12-27"]);

    invoke_lambda(&lambda(&t), schedule_event(spend::UPDATE_FX_JOB))
        .await
        .unwrap();
    let stored = repo
        .rate_on("2026-12-27")
        .await
        .unwrap()
        .expect("retry stores the rate row");
    assert_eq!(stored.rates.get("USD").map(String::as_str), Some("1.10"));
    assert_eq!(t.fx.calls(), vec!["2026-12-27", "2026-12-27"]);
}
