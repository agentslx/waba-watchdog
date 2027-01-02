//! Seam 1: BSP Reconciliation (ticket 39): submitting a BSP invoice (CSV or
//! typed rows), comparing it with stored Meta-Reported Spend and the Rate
//! Card, honest states, FX conversion, validation errors, Workspace
//! isolation and the feature flag.

mod common;

use std::collections::BTreeMap;

use common::{ADMIN_ID, CUSTOMER, CUSTOMER_ID, CUSTOMER2, CUSTOMER2_ID, T0, TestApp, app, json};
use infra_db::{Entity, Key};
use infra_flags::{FlagStore, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shared_entities::flag_catalog::BSP_RECONCILIATION;
use spend::data::fx_store::DbFxRates;
use spend::data::pricing_store::{MetaBreakdownRow, MetaReportedDayRow};
use spend::domain::entities::bsp_invoice::{InvoiceCategory, MAX_INVOICE_CSV_BYTES};
use spend::domain::entities::fx::FxRate;
use spend::domain::repositories::FxRateRepository;
use workspace::data::datasources::db_datasource::MemberRow;

const PATH: &str = "/spend/bsp-reconciliation";

/// Seeds one Meta-Reported Spend day row with its Category/Market slices.
async fn seed_meta(
    t: &TestApp,
    ws: &str,
    waba: &str,
    date: &str,
    currency: &str,
    slices: &[(&str, &str, i64, Option<i64>)],
) {
    let volume: i64 = slices.iter().map(|s| s.2).sum();
    let returned = slices.iter().any(|s| s.3.is_some());
    let cost_micros: i64 = slices.iter().filter_map(|s| s.3).sum();
    let row = MetaReportedDayRow {
        workspace_id: ws.to_owned(),
        date: date.to_owned(),
        waba_id: waba.to_owned(),
        currency: currency.to_owned(),
        volume,
        cost_micros,
        cost_returned: returned,
        updated_at: T0,
        breakdown: slices
            .iter()
            .map(|(market, category, volume, cost)| MetaBreakdownRow {
                market: (*market).to_owned(),
                category: (*category).to_owned(),
                volume: *volume,
                cost_micros: cost.unwrap_or(0),
                cost_returned: cost.is_some(),
            })
            .collect(),
    };
    t.db.table::<MetaReportedDayRow>().put(&row).await.unwrap();
}

/// Pre-ticket-39 `meta_reported_spend` row: no `breakdown` field at all.
#[derive(Serialize, Deserialize)]
struct LegacyMetaReportedDayRow {
    workspace_id: String,
    date: String,
    waba_id: String,
    currency: String,
    volume: i64,
    cost_micros: i64,
    cost_returned: bool,
    updated_at: i64,
}

impl Entity for LegacyMetaReportedDayRow {
    const TABLE: &'static str = "meta_reported_spend";

    fn key(&self) -> Key {
        MetaReportedDayRow::key_of(
            &self.workspace_id,
            &self.date,
            &self.waba_id,
            &self.currency,
        )
    }
}

async fn seed_fx(t: &TestApp, date: &str, rates: &[(&str, &str)]) {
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

async fn setup() -> (TestApp, String) {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    (t, ws)
}

fn row<'a>(body: &'a Value, category: &str, market: Option<&str>) -> &'a Value {
    body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["category"] == category
                && match market {
                    Some(m) => r["market"] == m,
                    None => r["market"].is_null(),
                }
        })
        .unwrap_or_else(|| panic!("no row {category}/{market:?}: {body}"))
}

#[tokio::test]
async fn an_agreeable_invoice_matches_meta_and_the_rate_card() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[
            ("Brazil", "marketing", 1000, Some(62_500_000)),
            ("Brazil", "utility", 200, Some(1_360_000)),
        ],
    )
    .await;

    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "Marketing", "market": "Brazil", "volume": 1000, "amount_micros": 62_500_000 },
            { "category": "utility", "market": "brazil", "volume": 200, "amount_micros": 1_360_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    assert_eq!(created["submission"]["period"], "2026-12");
    assert_eq!(created["submission"]["currency"], "USD");
    assert_eq!(created["submission"]["submitted_by"], CUSTOMER_ID);
    assert_eq!(created["submission"]["submitted_at"], T0);
    assert_eq!(created["submission"]["row_count"], 2);
    let id = created["submission"]["id"].as_str().unwrap().to_owned();

    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(marketing["volume"], 1000);
    assert_eq!(marketing["bsp_amount_micros"], 62_500_000);
    assert_eq!(
        marketing["meta"],
        json!({
            "state": "compared",
            "volume": 1000,
            "volume_gap": 0,
            "cost_micros": 62_500_000,
            "currency": "USD",
            "converted": false,
            "rate_date": null,
            "gap_micros": 0,
            "gap_percent": 0.0,
        })
    );
    assert_eq!(
        marketing["rate_card"],
        json!({
            "state": "estimated",
            "rate_micros": 62_500,
            "rate_currency": "USD",
            "estimate_micros": 62_500_000,
            "currency": "USD",
            "converted": false,
            "rate_date": null,
            "gap_micros": 0,
            "gap_percent": 0.0,
        })
    );
    let utility = row(&created, "utility", Some("brazil"));
    assert_eq!(utility["meta"]["cost_micros"], 1_360_000);
    assert_eq!(utility["rate_card"]["rate_micros"], 6_800);
    assert_eq!(utility["rate_card"]["estimate_micros"], 1_360_000);
    assert_eq!(utility["meta"]["gap_micros"], 0);
    assert_eq!(utility["rate_card"]["gap_micros"], 0);

    // The stored submission is returned by GET latest and by id.
    let latest = json(&t.get(Some(CUSTOMER), PATH).await);
    assert_eq!(latest, created);
    let by_id = json(&t.get(Some(CUSTOMER), &format!("{PATH}/{id}")).await);
    assert_eq!(by_id, created);
}

#[tokio::test]
async fn authentication_international_is_folded_into_authentication() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[
            ("Brazil", "authentication", 100, Some(680_000)),
            ("Brazil", "authentication_international", 50, Some(750_000)),
        ],
    )
    .await;

    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "Authentication", "market": "Brazil", "volume": 150, "amount_micros": 1_500_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let auth = row(&created, "authentication", Some("Brazil"));
    assert_eq!(auth["meta"]["state"], "compared");
    assert_eq!(auth["meta"]["volume"], 150);
    assert_eq!(auth["meta"]["volume_gap"], 0);
    assert_eq!(auth["meta"]["cost_micros"], 1_430_000);
    assert_eq!(auth["meta"]["gap_micros"], 70_000);
    assert!((auth["meta"]["gap_percent"].as_f64().unwrap() - 70_000.0 / 1_430_000.0).abs() < 1e-12);
    assert_eq!(auth["rate_card"]["state"], "estimated");
}

#[tokio::test]
async fn zero_reference_meta_cost_still_exposes_the_gap_amount() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[("Brazil", "marketing", 0, Some(0))],
    )
    .await;

    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 0, "amount_micros": 12_500_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(marketing["meta"]["state"], "compared");
    assert_eq!(marketing["meta"]["cost_micros"], 0);
    assert_eq!(marketing["meta"]["gap_micros"], 12_500_000);
    assert!(marketing["meta"]["gap_percent"].is_null());
}

#[tokio::test]
async fn a_meta_row_without_breakdown_still_parses_and_compares_as_no_data() {
    let (t, ws) = setup().await;
    let old = LegacyMetaReportedDayRow {
        workspace_id: ws.clone(),
        date: "2026-12-10".to_owned(),
        waba_id: "1001".to_owned(),
        currency: "USD".to_owned(),
        volume: 1000,
        cost_micros: 62_500_000,
        cost_returned: true,
        updated_at: T0,
    };
    t.db.table::<LegacyMetaReportedDayRow>()
        .put(&old)
        .await
        .unwrap();

    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 1000, "amount_micros": 62_500_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(marketing["meta"]["state"], "no_data");
    assert!(marketing["meta"]["volume"].is_null());
    assert!(marketing["meta"]["gap_micros"].is_null());
    assert!(marketing["meta"]["gap_percent"].is_null());
}

#[tokio::test]
async fn divergent_markup_and_honest_unpriced_states_are_exposed() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[
            ("Brazil", "marketing", 1000, Some(62_500_000)),
            ("Brazil", "utility", 200, None),
        ],
    )
    .await;

    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 1000, "amount_micros": 70_000_000 },
            { "category": "utility", "market": "Brazil", "volume": 190, "amount_micros": 2_000_000 },
            { "category": "marketing", "market": "Unknownia", "volume": 10, "amount_micros": 5_000_000 },
            { "category": "service", "market": "Brazil", "volume": 100, "amount_micros": 0 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);

    // BSP charged more than both Meta and the list rate.
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(marketing["meta"]["state"], "compared");
    assert_eq!(marketing["meta"]["gap_micros"], 7_500_000);
    assert!((marketing["meta"]["gap_percent"].as_f64().unwrap() - 0.12).abs() < 1e-12);
    assert_eq!(marketing["rate_card"]["state"], "estimated");
    assert_eq!(marketing["rate_card"]["gap_micros"], 7_500_000);
    assert!((marketing["rate_card"]["gap_percent"].as_f64().unwrap() - 0.12).abs() < 1e-12);

    // Meta returned volume but hid cost: honest state, no guessed gap or percent.
    let utility = row(&created, "utility", Some("Brazil"));
    assert_eq!(
        utility["meta"],
        json!({
            "state": "cost_not_returned",
            "volume": 200,
            "volume_gap": -10,
            "cost_micros": null,
            "currency": null,
            "converted": false,
            "rate_date": null,
            "gap_micros": null,
            "gap_percent": null,
        })
    );
    assert_eq!(utility["rate_card"]["state"], "estimated");
    assert_eq!(utility["rate_card"]["estimate_micros"], 190 * 6_800);
    assert_eq!(utility["rate_card"]["gap_micros"], 2_000_000 - 190 * 6_800);
    let expected = (2_000_000 - 190 * 6_800) as f64 / (190 * 6_800) as f64;
    assert!((utility["rate_card"]["gap_percent"].as_f64().unwrap() - expected).abs() < 1e-12);

    // A Market the Rate Card does not name: no Meta data and no guessed rate.
    let unknown = row(&created, "marketing", Some("Unknownia"));
    assert_eq!(unknown["meta"]["state"], "no_data");
    assert!(unknown["meta"]["volume"].is_null());
    assert!(unknown["meta"]["gap_micros"].is_null());
    assert_eq!(
        unknown["rate_card"],
        json!({
            "state": "unknown_market",
            "rate_micros": null,
            "rate_currency": null,
            "estimate_micros": null,
            "currency": null,
            "converted": false,
            "rate_date": null,
            "gap_micros": null,
            "gap_percent": null,
        })
    );

    // Service has no Rate Card column: unpriced, never guessed.
    let service = row(&created, "service", Some("Brazil"));
    assert_eq!(service["meta"]["state"], "no_data");
    assert_eq!(service["rate_card"]["state"], "no_rate");
    assert!(service["rate_card"]["estimate_micros"].is_null());
    assert_eq!(service["rate_card"]["rate_currency"], "USD");
}

#[tokio::test]
async fn rate_card_multiplication_overflow_is_unpriced_not_clamped() {
    let (t, _ws) = setup().await;
    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 1_000_000_000_000_000_i64,
              "amount_micros": 1_000_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(
        marketing["rate_card"],
        json!({
            "state": "overflow",
            "rate_micros": 62_500,
            "rate_currency": "USD",
            "estimate_micros": null,
            "currency": null,
            "converted": false,
            "rate_date": null,
            "gap_micros": null,
            "gap_percent": null,
        })
    );
}

#[tokio::test]
async fn fx_rates_convert_meta_and_rate_card_into_the_invoice_currency() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[("Brazil", "marketing", 1000, Some(62_500_000))],
    )
    .await;
    // 1 EUR = 1.25 USD; the period end (2026-12-31) uses the latest earlier row.
    seed_fx(&t, "2026-12-27", &[("USD", "1.25")]).await;

    let body = json!({
        "period": "2026-12",
        "currency": "EUR",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 1000, "amount_micros": 50_000_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(
        marketing["meta"],
        json!({
            "state": "compared",
            "volume": 1000,
            "volume_gap": 0,
            "cost_micros": 50_000_000,
            "currency": "EUR",
            "converted": true,
            "rate_date": "2026-12-27",
            "gap_micros": 0,
            "gap_percent": 0.0,
        })
    );
    assert_eq!(
        marketing["rate_card"],
        json!({
            "state": "estimated",
            "rate_micros": 62_500,
            "rate_currency": "USD",
            "estimate_micros": 50_000_000,
            "currency": "EUR",
            "converted": true,
            "rate_date": "2026-12-27",
            "gap_micros": 0,
            "gap_percent": 0.0,
        })
    );
}

#[tokio::test]
async fn without_fx_rates_amounts_stay_in_their_currency_and_no_gap_is_guessed() {
    let (t, ws) = setup().await;
    seed_meta(
        &t,
        &ws,
        "1001",
        "2026-12-10",
        "USD",
        &[("Brazil", "marketing", 1000, Some(62_500_000))],
    )
    .await;

    let body = json!({
        "period": "2026-12",
        "currency": "EUR",
        "rows": [
            { "category": "marketing", "market": "Brazil", "volume": 1000, "amount_micros": 50_000_000 },
        ],
    });
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    let marketing = row(&created, "marketing", Some("Brazil"));
    assert_eq!(
        marketing["meta"],
        json!({
            "state": "compared",
            "volume": 1000,
            "volume_gap": 0,
            "cost_micros": 62_500_000,
            "currency": "USD",
            "converted": false,
            "rate_date": null,
            "gap_micros": null,
            "gap_percent": null,
        })
    );
    assert_eq!(
        marketing["rate_card"],
        json!({
            "state": "estimated",
            "rate_micros": 62_500,
            "rate_currency": "USD",
            "estimate_micros": 62_500_000,
            "currency": "USD",
            "converted": false,
            "rate_date": null,
            "gap_micros": null,
            "gap_percent": null,
        })
    );
}

async fn invoice_error(t: &TestApp, body: Value) -> (u16, Value) {
    let r = t.post(Some(CUSTOMER), PATH, &body).await;
    (r.status.as_u16(), json(&r))
}

#[tokio::test]
async fn csv_upload_parses_the_documented_format_and_refuses_bad_lines() {
    let (t, _ws) = setup().await;
    let valid = "# December invoice\n\ncategory,market,volume,amount\nMarketing,Brazil,1000,62.50\nUtility,,200,1.36\nService,*,10,0\n";
    let r = t
        .post(
            Some(CUSTOMER),
            PATH,
            &json!({ "period": "2026-12", "currency": "usd", "csv": valid }),
        )
        .await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    assert_eq!(created["submission"]["currency"], "USD");
    assert_eq!(
        row(&created, "marketing", Some("Brazil"))["bsp_amount_micros"],
        62_500_000
    );
    assert_eq!(
        row(&created, "utility", None)["bsp_amount_micros"],
        1_360_000
    );
    assert_eq!(row(&created, "service", None)["volume"], 10);

    // The Market column is optional (3-column header).
    let three = "category,volume,amount\nmarketing,10,5.5\n";
    let r = t
        .post(
            Some(CUSTOMER),
            PATH,
            &json!({ "period": "2026-12", "currency": "USD", "csv": three }),
        )
        .await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    assert_eq!(
        row(&created, "marketing", None)["bsp_amount_micros"],
        5_500_000
    );

    // Wrong column count on line 3.
    let bad_columns =
        "category,market,volume,amount\nmarketing,Brazil,1000,62.50\nutility,Brazil,200\n";
    let (status, body) = invoice_error(
        &t,
        json!({ "period": "2026-12", "currency": "USD", "csv": bad_columns }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        json!({ "code": "invalid_invoice", "line": 3, "problem": "columns" })
    );

    // Bad Category on line 3.
    let bad_category =
        "category,market,volume,amount\nmarketing,Brazil,1000,62.50\npromo,Brazil,1,1\n";
    let (status, body) = invoice_error(
        &t,
        json!({ "period": "2026-12", "currency": "USD", "csv": bad_category }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        json!({ "code": "invalid_invoice", "line": 3, "problem": "category" })
    );

    // Bad volume and amount.
    for (value, problem) in [("ten", "volume"), ("-1", "volume"), ("1.5", "volume")] {
        let csv = format!("category,market,volume,amount\nmarketing,Brazil,{value},1\n");
        let (status, body) = invoice_error(
            &t,
            json!({ "period": "2026-12", "currency": "USD", "csv": csv }),
        )
        .await;
        assert_eq!(status, 400);
        assert_eq!(
            body,
            json!({ "code": "invalid_invoice", "line": 2, "problem": problem })
        );
    }
    for amount in ["1.2345678", "abc", "-1", "1."] {
        let csv = format!("category,market,volume,amount\nmarketing,Brazil,1,\"{amount}\"\n");
        let (status, body) = invoice_error(
            &t,
            json!({ "period": "2026-12", "currency": "USD", "csv": csv }),
        )
        .await;
        assert_eq!(status, 400, "{amount}");
        assert_eq!(
            body,
            json!({ "code": "invalid_invoice", "line": 2, "problem": "amount" })
        );
    }

    // Duplicate Category + Market (case-insensitive).
    let duplicate = "category,market,volume,amount\nmarketing,Brazil,1,1\nmarketing,brazil,2,2\n";
    let (status, body) = invoice_error(
        &t,
        json!({ "period": "2026-12", "currency": "USD", "csv": duplicate }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        json!({ "code": "invalid_invoice", "line": 3, "problem": "duplicate_row" })
    );

    // Header with no rows.
    let empty = "category,market,volume,amount\n";
    let (status, body) = invoice_error(
        &t,
        json!({ "period": "2026-12", "currency": "USD", "csv": empty }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        json!({ "code": "invalid_invoice", "line": 1, "problem": "no_rows" })
    );

    // Too large (line 0 = whole file).
    let huge = "x".repeat(MAX_INVOICE_CSV_BYTES + 1);
    let (status, body) = invoice_error(
        &t,
        json!({ "period": "2026-12", "currency": "USD", "csv": huge }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        json!({ "code": "invalid_invoice", "line": 0, "problem": "too_large" })
    );
}

#[tokio::test]
async fn a_near_cap_csv_with_heavy_json_escaping_reaches_the_invoice_parser() {
    let (t, _ws) = setup().await;
    // A comment line of control characters stays under the 128 KiB CSV cap,
    // but JSON escaping expands each one to six bytes (well past 2 * cap).
    let pad = "\u{1}".repeat(MAX_INVOICE_CSV_BYTES - 64);
    let csv = format!("category,market,volume,amount\nmarketing,Brazil,1,1\n#{pad}");
    assert!(csv.len() <= MAX_INVOICE_CSV_BYTES);
    assert!(serde_json::to_string(&csv).unwrap().len() > 2 * MAX_INVOICE_CSV_BYTES + 4096);
    let r = t
        .post(
            Some(CUSTOMER),
            PATH,
            &json!({ "period": "2026-12", "currency": "USD", "csv": csv }),
        )
        .await;
    assert_eq!(r.status.as_u16(), 201, "{}", r.body);
    let created = json(&r);
    assert_eq!(row(&created, "marketing", Some("Brazil"))["volume"], 1);
}

#[tokio::test]
async fn typed_rows_and_period_currency_are_validated() {
    let (t, _ws) = setup().await;
    for (body, expected) in [
        (
            json!({ "period": "2026-13", "currency": "USD", "rows": [
                { "category": "marketing", "market": "Brazil", "volume": 1, "amount_micros": 1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "period" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "US", "rows": [
                { "category": "marketing", "market": "Brazil", "volume": 1, "amount_micros": 1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "currency" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "USD", "rows": [] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "no_rows" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "USD", "rows": [
                { "category": "promo", "market": "Brazil", "volume": 1, "amount_micros": 1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "category" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "USD", "rows": [
                { "category": "marketing", "market": "Brazil", "volume": -1, "amount_micros": 1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "volume" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "USD", "rows": [
                { "category": "marketing", "market": "Brazil", "volume": 1, "amount_micros": -1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "amount" }),
        ),
        (
            json!({ "period": "2026-12", "currency": "USD", "rows": [
                { "category": "marketing", "market": "Brazil", "volume": 1, "amount_micros": 1 },
                { "category": "marketing", "market": "brazil", "volume": 1, "amount_micros": 1 }
            ] }),
            json!({ "code": "invalid_invoice", "line": 0, "problem": "duplicate_row" }),
        ),
    ] {
        let (status, body) = invoice_error(&t, body.clone()).await;
        assert_eq!(status, 400, "{body}: {}", body);
        assert_eq!(body, expected, "{body}");
    }

    // Exactly one of csv or rows.
    let both = json!({ "period": "2026-12", "currency": "USD", "csv": "category,volume,amount\nmarketing,1,1\n",
        "rows": [{ "category": "marketing", "volume": 1, "amount_micros": 1 }] });
    let (status, body) = invoice_error(&t, both).await;
    assert_eq!(status, 400);
    assert_eq!(body, json!({ "code": "invalid_body" }));
    let neither = json!({ "period": "2026-12", "currency": "USD" });
    let (status, body) = invoice_error(&t, neither).await;
    assert_eq!(status, 400);
    assert_eq!(body, json!({ "code": "invalid_body" }));

    // Exclusivity is refused before field validation.
    let both_and_bad_period = json!({
        "period": "2026-13", "currency": "XX",
        "csv": "category,volume,amount\nmarketing,1,1\n",
        "rows": [{ "category": "marketing", "volume": 1, "amount_micros": 1 }],
    });
    let (status, body) = invoice_error(&t, both_and_bad_period).await;
    assert_eq!(status, 400);
    assert_eq!(body, json!({ "code": "invalid_body" }));
    let neither_and_bad_currency = json!({ "period": "2026-12", "currency": "XX" });
    let (status, body) = invoice_error(&t, neither_and_bad_currency).await;
    assert_eq!(status, 400);
    assert_eq!(body, json!({ "code": "invalid_body" }));
}

#[tokio::test]
async fn posting_requires_the_workspace_owner_while_reading_is_open_to_members() {
    let (t, ws) = setup().await;
    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [{ "category": "marketing", "market": "Brazil", "volume": 10, "amount_micros": 625_000 }],
    });
    let created = t.post(Some(CUSTOMER), PATH, &body).await;
    assert_eq!(created.status.as_u16(), 201, "{}", created.body);
    let id = json(&created)["submission"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    t.db.table::<MemberRow>()
        .put(&MemberRow {
            workspace_id: ws,
            user_id: CUSTOMER2_ID.to_owned(),
            role: "member".to_owned(),
            joined_at: T0,
        })
        .await
        .unwrap();

    // Any member can read, but only the owner can submit an invoice.
    let latest = t.get(Some(CUSTOMER2), PATH).await;
    assert_eq!(latest.status.as_u16(), 200, "{}", latest.body);
    let by_id = t.get(Some(CUSTOMER2), &format!("{PATH}/{id}")).await;
    assert_eq!(by_id.status.as_u16(), 200, "{}", by_id.body);
    let denied = t.post(Some(CUSTOMER2), PATH, &body).await;
    assert_eq!(denied.status.as_u16(), 403, "{}", denied.body);
    assert_eq!(json(&denied), json!({ "code": "forbidden" }));
}

#[tokio::test]
async fn another_workspace_cannot_see_or_fetch_the_submission() {
    let (t, _ws) = setup().await;
    let body = json!({
        "period": "2026-12",
        "currency": "USD",
        "rows": [{ "category": "marketing", "market": "Brazil", "volume": 10, "amount_micros": 625_000 }],
    });
    let first = json(&t.post(Some(CUSTOMER), PATH, &body).await);
    let id = first["submission"]["id"].as_str().unwrap().to_owned();

    t.sign_up_as(CUSTOMER2).await;
    let none = t.get(Some(CUSTOMER2), PATH).await;
    assert_eq!(none.status.as_u16(), 404, "{}", none.body);
    assert_eq!(json(&none)["code"], "not_found");
    let hidden = t.get(Some(CUSTOMER2), &format!("{PATH}/{id}")).await;
    assert_eq!(hidden.status.as_u16(), 404, "{}", hidden.body);
    assert_eq!(json(&hidden)["code"], "not_found");

    let second_body = json!({
        "period": "2026-11",
        "currency": "EUR",
        "rows": [{ "category": "utility", "volume": 5, "amount_micros": 34_000 }],
    });
    let second = json(&t.post(Some(CUSTOMER2), PATH, &second_body).await);
    let second_id = second["submission"]["id"].as_str().unwrap().to_owned();
    assert_ne!(second_id, id);
    assert_eq!(second["submission"]["period"], "2026-11");
    // The second Workspace still sees only its own submission.
    let latest = json(&t.get(Some(CUSTOMER2), PATH).await);
    assert_eq!(latest["submission"]["id"], second_id);
    let own = json(&t.get(Some(CUSTOMER), &format!("{PATH}/{id}")).await);
    assert_eq!(own["submission"]["id"], id);
}

#[tokio::test]
async fn the_flag_gates_the_routes_and_requires_auth_first() {
    let (t, ws) = setup().await;
    assert_eq!(t.get(None, PATH).await.status.as_u16(), 401);
    FlagStore::new(t.db.clone())
        .set(
            BSP_RECONCILIATION,
            &Scope::Workspace(ws.clone()),
            Some(false),
            T0,
            ADMIN_ID,
        )
        .await
        .unwrap();

    let latest = t.get(Some(CUSTOMER), PATH).await;
    assert_eq!(latest.status.as_u16(), 403, "{}", latest.body);
    assert_eq!(json(&latest), json!({ "code": "feature_disabled" }));
    let created = t
        .post(
            Some(CUSTOMER),
            PATH,
            &json!({
                "period": "2026-12",
                "currency": "USD",
                "rows": [{ "category": "marketing", "volume": 1, "amount_micros": 1 }],
            }),
        )
        .await;
    assert_eq!(created.status.as_u16(), 403);
    assert_eq!(json(&created)["code"], "feature_disabled");
    let by_id = t.get(Some(CUSTOMER), &format!("{PATH}/some-id")).await;
    assert_eq!(by_id.status.as_u16(), 403);
    assert_eq!(json(&by_id)["code"], "feature_disabled");

    // Another Workspace keeps the default (on).
    t.sign_up_as(CUSTOMER2).await;
    let other = t.get(Some(CUSTOMER2), PATH).await;
    assert_eq!(other.status.as_u16(), 404, "{}", other.body);
    assert_eq!(json(&other)["code"], "not_found");
}

#[test]
fn the_four_invoice_categories_map_to_the_rate_card_categories() {
    assert_eq!(
        InvoiceCategory::parse("Marketing"),
        Some(InvoiceCategory::Marketing)
    );
    assert_eq!(
        InvoiceCategory::parse("utility"),
        Some(InvoiceCategory::Utility)
    );
    assert_eq!(
        InvoiceCategory::parse("AUTHENTICATION"),
        Some(InvoiceCategory::Authentication)
    );
    assert_eq!(
        InvoiceCategory::parse(" service "),
        Some(InvoiceCategory::Service)
    );
    assert_eq!(InvoiceCategory::parse("promo"), None);
    assert_eq!(
        InvoiceCategory::Authentication.rate_category().as_str(),
        "authentication"
    );
    assert_eq!(InvoiceCategory::Service.rate_category().as_str(), "service");
}
