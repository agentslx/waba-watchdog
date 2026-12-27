//! Seam 1: Regional Bands (ticket 34). The band comes from the countries of
//! the monitored Phone Numbers (`regional_band.countries` from `ingest`),
//! is shown on `GET /billing`, and decides the Paddle price ids of a
//! checkout or Plan change. The client never chooses it.

mod common;

use common::{ANN, T0, TestApp, app, app_with_price_bands};
use infra_clock::{Clock, DAY};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

const WS: &str = "ws_ann";
const SUB: &str = "sub_01jfakesubscriptionann0000";

async fn signed_in() -> TestApp {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app
}

async fn band(app: &TestApp) -> Value {
    let res = app.billing(ANN).await;
    assert_eq!(res.status, 200, "{}", res.body);
    res.body["price_band"].clone()
}

fn price_ids(res: &common::Res) -> Vec<(String, u64)> {
    assert_eq!(res.status, 200, "{}", res.body);
    res.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["price_id"].as_str().unwrap().to_owned(),
                i["quantity"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn ids(list: &[(&str, u64)]) -> Vec<(String, u64)> {
    list.iter().map(|(p, q)| ((*p).to_owned(), *q)).collect()
}

async fn checkout(app: &TestApp, body: Value) -> common::Res {
    app.post("/billing/checkout", ANN, body).await
}

#[tokio::test]
async fn list_prices_until_numbers_are_known_then_the_band_of_their_countries() {
    let app = signed_in().await;
    assert_eq!(band(&app).await, json!("A"));

    app.deliver_band_countries(WS, &[Some("IN"), Some("ID")], T0 + 10)
        .await;
    assert_eq!(band(&app).await, json!("C"));

    // A US number joins: the smallest discount wins.
    app.deliver_band_countries(WS, &[Some("IN"), Some("US")], T0 + 20)
        .await;
    assert_eq!(band(&app).await, json!("A"));

    // A late, older snapshot (redelivery, out of order) changes nothing.
    app.deliver_band_countries(WS, &[Some("IN")], T0 + 15).await;
    assert_eq!(band(&app).await, json!("A"));

    // The US number goes; a number without a known country keeps A.
    app.deliver_band_countries(WS, &[Some("BR"), None], T0 + 30)
        .await;
    assert_eq!(band(&app).await, json!("A"));
    app.deliver_band_countries(WS, &[Some("BR"), Some("IN")], T0 + 40)
        .await;
    assert_eq!(band(&app).await, json!("B"));
}

#[tokio::test]
async fn another_workspaces_numbers_do_not_count() {
    let app = signed_in().await;
    app.deliver_band_countries("ws_other", &[Some("IN")], T0 + 10)
        .await;
    assert_eq!(band(&app).await, json!("A"));
}

#[tokio::test]
async fn band_c_checkout_charges_band_c_price_ids() {
    let app = signed_in().await;
    app.deliver_band_countries(WS, &[Some("IN")], T0 + 10).await;

    let res = checkout(
        &app,
        json!({"plan": "pro", "cycle": "monthly", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_pro_m_c", 1)]));

    let res = checkout(
        &app,
        json!({"plan": "agency", "cycle": "annual", "wabas": 60, "locale": "en"}),
    )
    .await;
    assert_eq!(
        price_ids(&res),
        ids(&[
            ("pri_agency_y_c", 1),
            ("pri_extra_y_c", 40),
            ("pri_bulk_y_c", 10)
        ])
    );
}

#[tokio::test]
async fn band_b_checkout_charges_band_b_price_ids() {
    let app = signed_in().await;
    app.deliver_band_countries(WS, &[Some("MX")], T0 + 10).await;
    let res = checkout(
        &app,
        json!({"plan": "pro", "cycle": "annual", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_pro_y_b", 1)]));
}

#[tokio::test]
async fn discounted_starter_is_annual_only() {
    let app = signed_in().await;
    app.deliver_band_countries(WS, &[Some("VN")], T0 + 10).await;

    let res = checkout(
        &app,
        json!({"plan": "starter", "cycle": "monthly", "locale": "en"}),
    )
    .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (422, json!("cycle_not_offered"))
    );
    let res = checkout(
        &app,
        json!({"plan": "starter", "cycle": "annual", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_starter_y_c", 1)]));
}

#[tokio::test]
async fn band_a_keeps_list_prices_and_monthly_starter() {
    let app = signed_in().await;
    app.deliver_band_countries(WS, &[Some("DE")], T0 + 10).await;
    let res = checkout(
        &app,
        json!({"plan": "starter", "cycle": "monthly", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_starter_m", 1)]));
}

#[tokio::test]
async fn the_client_cannot_pick_a_band() {
    let app = signed_in().await;
    let res = checkout(
        &app,
        json!({"plan": "pro", "cycle": "monthly", "locale": "en", "price_band": "C", "band": "c"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_pro_m", 1)]));
}

#[tokio::test]
async fn a_band_without_its_paddle_prices_pays_list_prices() {
    // Only band C prices are configured.
    let (app, fake) = app_with_price_bands(&["c"]).await;
    app.workspace_of(ANN, WS, T0).await;
    app.deliver_band_countries(WS, &[Some("BR")], T0 + 10).await;
    assert_eq!(band(&app).await, json!("A"));
    let res = checkout(
        &app,
        json!({"plan": "starter", "cycle": "monthly", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_fake_starter_monthly", 1)]));
    assert_eq!(fake.checkouts()[0].price_band, None);

    app.deliver_band_countries(WS, &[Some("IN")], T0 + 20).await;
    assert_eq!(band(&app).await, json!("C"));
    let res = checkout(
        &app,
        json!({"plan": "pro", "cycle": "monthly", "locale": "en"}),
    )
    .await;
    assert_eq!(price_ids(&res), ids(&[("pri_fake_pro_monthly_c", 1)]));
}

/// Paddle's view of the Subscription after a change (fixture shape).
async fn live_pro_monthly(app: &TestApp) {
    let body: Value =
        serde_json::from_str(&TestApp::fixture("subscription_created_pro_monthly")).unwrap();
    let at = infra_payments::paddle::parse_rfc3339_ms(body["occurred_at"].as_str().unwrap())
        .unwrap()
        / 1000;
    app.clock.set(at + 2);
    let res = app.paddle("subscription_created_pro_monthly").await;
    assert_eq!(res.status, 200, "{}", res.body);
}

#[tokio::test]
async fn a_band_change_leaves_the_subscription_and_a_plan_change_uses_the_band_now() {
    let app = signed_in().await;
    app.clock.set(T0 + DAY);
    live_pro_monthly(&app).await;
    let now = app.clock.now();

    // Numbers move to band C: the bought Subscription is not touched (no
    // PATCH is mounted; any Paddle call would fail the test).
    app.deliver_band_countries(WS, &[Some("IN")], now).await;
    let b = app.billing(ANN).await.body;
    assert_eq!(b["price_band"], "C");
    assert_eq!(b["subscription"]["plan"], "pro");
    assert_eq!(b["subscription"]["cycle"], "monthly");

    // Same Plan and cycle: nothing to change, even in another band.
    let res = app
        .post(
            "/billing/subscription",
            ANN,
            json!({"plan": "pro", "cycle": "monthly"}),
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (422, json!("already_on_plan"))
    );

    // Monthly Starter is not sold in band C.
    let res = app
        .post(
            "/billing/subscription",
            ANN,
            json!({"plan": "starter", "cycle": "monthly"}),
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (422, json!("cycle_not_offered"))
    );

    // A real change is priced in band C.
    let mut agency: Value = serde_json::from_str(&TestApp::fixture(
        "subscription_updated_upgrade_agency_annual",
    ))
    .unwrap();
    Mock::given(method("PATCH"))
        .and(path(format!("/subscriptions/{SUB}")))
        .and(body_partial_json(json!({"items": [
            {"price_id": "pri_agency_y_c", "quantity": 1},
            {"price_id": "pri_extra_y_c", "quantity": 2}
        ]})))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"data": agency["data"].take()})),
        )
        .expect(1)
        .mount(&app.paddle_api)
        .await;
    let res = app
        .post(
            "/billing/subscription",
            ANN,
            json!({"plan": "agency", "cycle": "annual", "wabas": 12}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["plan"], "agency");
    assert_eq!(res.body["price_band"], "C");
}

#[tokio::test]
async fn a_webhook_with_regional_prices_maps_to_its_plan() {
    let app = signed_in().await;
    let mut body: Value =
        serde_json::from_str(&TestApp::fixture("subscription_created_pro_monthly")).unwrap();
    for item in body["data"]["items"].as_array_mut().unwrap() {
        let id = item["price"]["id"].as_str().unwrap().to_owned();
        item["price"]["id"] = json!(format!("{id}_c"));
    }
    let at = infra_payments::paddle::parse_rfc3339_ms(body["occurred_at"].as_str().unwrap())
        .unwrap()
        / 1000;
    app.clock.set(at + 2);
    let res = app.paddle_body(body.to_string()).await;
    assert_eq!(res.body, json!({"status": "processed"}));
    assert_eq!(app.billing(ANN).await.body["plan"], "pro");
}
