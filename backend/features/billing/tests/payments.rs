//! Seam 1: Paddle checkout, webhooks and customer portal. Webhooks are the
//! recorded-shape fixtures in `tests/fixtures/paddle_webhooks`, signed with
//! the fake secret at the fake clock's time; the Paddle API is wiremock.

mod common;

use common::{ANN, APP_URL, BEN, T0, TestApp, app};
use infra_clock::DAY;
use serde_json::{Value, json};
use shared_entities::entitlements::{ChangeReason, EntitlementsChanged, PlanId, event_types};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const WS: &str = "ws_ann";
const SUB: &str = "sub_01jfakesubscriptionann0000";
const CUSTOMER: &str = "ctm_01jfakecustomerann00000000";

/// 2027-01-02T09:00:00Z, about when the first fixture happened.
const PURCHASE: i64 = T0 + DAY + 9 * 3600;

async fn signed_in() -> TestApp {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.clock.set(PURCHASE);
    app
}

fn changes(app: &TestApp) -> Vec<EntitlementsChanged> {
    app.bus
        .published_of(event_types::ENTITLEMENTS_CHANGED)
        .into_iter()
        .map(|e| e.decode().unwrap())
        .collect()
}

/// Sets the clock to just after `fixture` happened, then delivers it.
async fn deliver(app: &TestApp, fixture: &str) -> Value {
    let body: Value = serde_json::from_str(&TestApp::fixture(fixture)).unwrap();
    let at = infra_payments::paddle::parse_rfc3339_ms(body["occurred_at"].as_str().unwrap())
        .unwrap()
        / 1000;
    app.clock.set(at + 2);
    let res = app.paddle(fixture).await;
    assert_eq!(res.status, 200, "{fixture}: {}", res.body);
    res.body
}

#[tokio::test]
async fn first_payment_moves_the_workspace_to_the_paid_plan_and_ends_the_trial() {
    let app = signed_in().await;
    app.billing(ANN).await; // trial running

    let res = deliver(&app, "subscription_created_pro_monthly").await;
    assert_eq!(res, json!({"status": "processed"}));

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "pro");
    assert_eq!(b["base_plan"], "pro");
    assert_eq!(b["trial"], Value::Null);
    assert_eq!(b["trial_ended_at"], PURCHASE);
    assert_eq!(
        b["subscription"],
        json!({
            "plan": "pro", "cycle": "monthly", "status": "active", "projects": 1,
            // 2027-02-02T09:00:00Z
            "current_period_ends_at": 1_801_558_800, "cancel_at_period_end": false
        })
    );
    let last = changes(&app).pop().unwrap();
    assert_eq!(last.reason, ChangeReason::PlanChanged);
    assert_eq!(last.plan, PlanId::Pro);
    assert_eq!(last.base_plan, PlanId::Pro);
    assert_eq!(last.trial_ends_at, None);
    assert_eq!(last.changed_at, PURCHASE);
}

#[tokio::test]
async fn a_bad_missing_or_stale_signature_is_refused_and_changes_nothing() {
    let app = signed_in().await;
    app.billing(ANN).await;
    let before = changes(&app).len();
    let body = TestApp::fixture("subscription_created_pro_monthly");

    let forged = infra_payments::paddle::signature_header("pdl_ntfset_wrong", PURCHASE, &body);
    let res = app.paddle_signed(body.clone(), Some(&forged)).await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (401, json!("invalid_signature"))
    );
    assert_eq!(app.paddle_signed(body.clone(), None).await.status, 401);
    let stale =
        infra_payments::paddle::signature_header(common::PADDLE_SECRET, PURCHASE - 301, &body);
    assert_eq!(
        app.paddle_signed(body.clone(), Some(&stale)).await.status,
        401
    );
    let tampered = body.replace("ws_ann", "ws_ben");
    let sig = infra_payments::paddle::signature_header(common::PADDLE_SECRET, PURCHASE, &body);
    assert_eq!(app.paddle_signed(tampered, Some(&sig)).await.status, 401);

    assert_eq!(app.billing(ANN).await.body["base_plan"], "free");
    assert_eq!(changes(&app).len(), before);
}

#[tokio::test]
async fn a_redelivered_event_is_processed_once() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    let after_first = changes(&app).len();

    let again = deliver(&app, "subscription_created_pro_monthly").await;

    assert_eq!(again, json!({"status": "duplicate"}));
    assert_eq!(changes(&app).len(), after_first);
}

#[tokio::test]
async fn an_older_event_arriving_late_does_not_undo_a_newer_one() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    deliver(&app, "subscription_canceled").await;
    let published = changes(&app).len();

    // past_due (Feb 2) arrives after canceled (Feb 16).
    let res = deliver(&app, "subscription_past_due").await;

    assert_eq!(res, json!({"status": "ignored"}));
    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "free");
    assert_eq!(b["subscription"]["status"], "canceled");
    assert_eq!(changes(&app).len(), published);
}

#[tokio::test]
async fn created_arriving_after_updated_keeps_the_update() {
    let app = signed_in().await;
    deliver(&app, "subscription_updated_upgrade_agency_annual").await;
    deliver(&app, "subscription_created_pro_monthly").await;

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "agency");
    assert_eq!(b["subscription"]["cycle"], "annual");
}

#[tokio::test]
async fn upgrade_to_agency_grants_the_bought_projects() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;

    deliver(&app, "subscription_updated_upgrade_agency_annual").await;

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "agency");
    assert_eq!(b["subscription"]["projects"], 12);
    assert_eq!(b["entitlements"]["limits"]["projects"], 12);
    assert_eq!(b["entitlements"]["limits"]["integrations"], "unlimited");
    let last = changes(&app).pop().unwrap();
    assert_eq!(last.plan, PlanId::Agency);
    assert_eq!(
        last.entitlements.limits.projects,
        shared_entities::entitlements::Limit::Count(12)
    );
}

#[tokio::test]
async fn downgrade_to_starter_lowers_the_entitlements() {
    let app = signed_in().await;
    deliver(&app, "subscription_updated_upgrade_agency_annual").await;

    deliver(&app, "subscription_updated_downgrade_starter").await;

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "starter");
    assert_eq!(b["entitlements"]["limits"]["projects"], 1);
    assert_eq!(changes(&app).pop().unwrap().plan, PlanId::Starter);
}

#[tokio::test]
async fn cancel_at_period_end_keeps_the_plan_until_paddle_cancels() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    let published = changes(&app).len();

    deliver(&app, "subscription_updated_cancel_scheduled").await;

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "pro");
    assert_eq!(b["subscription"]["cancel_at_period_end"], true);
    // Entitlements did not change: nothing announced.
    assert_eq!(changes(&app).len(), published);

    deliver(&app, "subscription_canceled").await;
    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "free");
    assert_eq!(b["base_plan"], "free");
    assert_eq!(b["subscription"]["status"], "canceled");
    let last = changes(&app).pop().unwrap();
    assert_eq!(last.plan, PlanId::Free);
    assert_eq!(last.reason, ChangeReason::PlanChanged);
}

#[tokio::test]
async fn past_due_keeps_access_and_flags_the_subscription() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    let published = changes(&app).len();

    deliver(&app, "subscription_past_due").await;

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "pro");
    assert_eq!(b["subscription"]["status"], "past_due");
    assert_eq!(changes(&app).len(), published);
}

#[tokio::test]
async fn transaction_events_and_unknown_workspaces_are_acknowledged_only() {
    let app = signed_in().await;
    app.billing(ANN).await;
    for fixture in [
        "transaction_completed",
        "transaction_payment_failed",
        "subscription_created_without_workspace",
    ] {
        assert_eq!(
            deliver(&app, fixture).await,
            json!({"status": "ignored"}),
            "{fixture}"
        );
    }
    assert_eq!(app.billing(ANN).await.body["base_plan"], "free");
}

/// `subscription_created_pro_monthly` with the browser-set custom data
/// replaced by `custom_data`.
fn with_custom_data(custom_data: Value) -> String {
    let mut body: Value =
        serde_json::from_str(&TestApp::raw_fixture("subscription_created_pro_monthly")).unwrap();
    body["data"]["custom_data"] = custom_data;
    body.to_string()
}

#[tokio::test]
async fn a_subscription_for_another_workspace_without_its_token_is_ignored() {
    let app = signed_in().await;
    app.workspace_of(BEN, "ws_ben", T0).await;
    app.billing(ANN).await;
    app.billing(BEN).await;
    at_fixture_time(&app, "subscription_created_pro_monthly");

    // Ben opens a checkout for his Workspace, then edits the custom data in
    // the browser to name Ann's Workspace (with his token, none, or junk).
    for (i, custom) in [
        json!({"workspace_id": WS, "workspace_token": common::workspace_token("ws_ben")}),
        json!({"workspace_id": WS}),
        json!({"workspace_id": WS, "workspace_token": "v1.00ff"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body: Value = serde_json::from_str(&with_custom_data(custom.clone())).unwrap();
        body["event_id"] = json!(format!("evt_01jfake00000000000forged{i}"));
        let res = app.paddle_body(body.to_string()).await;
        assert_eq!(res.status, 200, "{custom}");
        assert_eq!(res.body, json!({"status": "ignored"}), "{custom}");
    }
    assert_eq!(app.billing(ANN).await.body["base_plan"], "free");
    assert_eq!(app.billing(BEN).await.body["base_plan"], "free");
}

#[tokio::test]
async fn updates_of_a_bound_subscription_need_no_token() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;

    // e.g. after rotating `checkout_binding_key`: the Workspace already
    // holds this Subscription, so its later events still apply.
    let mut body: Value = serde_json::from_str(&TestApp::raw_fixture(
        "subscription_updated_downgrade_starter",
    ))
    .unwrap();
    body["data"]["custom_data"] = json!({"workspace_id": WS, "workspace_token": "v1.old"});
    at_fixture_time(&app, "subscription_updated_downgrade_starter");
    let res = app.paddle_body(body.to_string()).await;
    assert_eq!(res.body, json!({"status": "processed"}));
    assert_eq!(app.billing(ANN).await.body["base_plan"], "starter");
}

#[tokio::test]
async fn a_signed_but_unreadable_webhook_is_acknowledged_and_counted() {
    // A signed event we cannot read (e.g. a price id missing from
    // PADDLE_PRICE_IDS) would fail every Paddle retry the same way: answer
    // 2xx so retries stop, count it on the health view, and leave the plan
    // alone. The operator fixes the config and replays it from Paddle.
    let app = signed_in().await;
    let res = app.paddle_body("{\"event_id\":1}".to_owned()).await;
    assert_eq!(
        (res.status, res.body["status"].clone()),
        (200, json!("unreadable"))
    );

    let mut unknown_price: Value =
        serde_json::from_str(&TestApp::fixture("subscription_created_pro_monthly")).unwrap();
    unknown_price["data"]["items"][0]["price"]["id"] = json!("pri_not_in_the_price_book");
    let res = app.paddle_body(unknown_price.to_string()).await;
    assert_eq!(
        (res.status, res.body["status"].clone()),
        (200, json!("unreadable"))
    );
    assert_ne!(app.billing(ANN).await.body["base_plan"], "pro");

    let health =
        infra_health::HealthCounters::new(app.db.clone(), std::sync::Arc::new(app.clock.clone()));
    let today = &health.days(1).await.unwrap()[0];
    assert_eq!(
        today.counts.get(infra_health::counters::EVENT_ERROR),
        Some(&2)
    );
}

#[tokio::test]
async fn checkout_prices_the_plan_for_paddle_js() {
    let app = signed_in().await;

    let res = app
        .post(
            "/billing/checkout",
            ANN,
            json!({"plan": "agency", "cycle": "annual", "projects": 60, "locale": "zh-CN"}),
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "items": [
                {"price_id": "pri_agency_y", "quantity": 1},
                {"price_id": "pri_extra_y", "quantity": 40},
                {"price_id": "pri_bulk_y", "quantity": 10}
            ],
            "custom_data": {"workspace_id": WS, "workspace_token": common::workspace_token(WS)},
            "customer": {"email": "ann@acme.example"},
            "discount_code": null,
            "discount_id": null,
            "locale": "zh-Hans",
            "success_url": format!("{APP_URL}/zh-CN/plan/?checkout=success")
        })
    );
}

#[tokio::test]
async fn checkout_refuses_free_contact_plans_and_bad_project_counts() {
    let app = signed_in().await;
    for (body, code) in [
        (
            json!({"plan": "free", "cycle": "monthly", "locale": "en"}),
            "invalid_plan",
        ),
        (
            json!({"plan": "scale", "cycle": "monthly", "locale": "en"}),
            "invalid_plan",
        ),
        (
            json!({"plan": "gold", "cycle": "monthly", "locale": "en"}),
            "invalid_body",
        ),
        (
            json!({"plan": "agency", "cycle": "monthly", "projects": 9, "locale": "en"}),
            "invalid_quantity",
        ),
        (
            json!({"plan": "agency", "cycle": "monthly", "projects": 1001, "locale": "en"}),
            "invalid_quantity",
        ),
    ] {
        let res = app.post("/billing/checkout", ANN, body.clone()).await;
        assert_eq!(res.body["code"], code, "{body}");
        assert!(res.status == 422 || res.status == 400, "{body}");
    }
}

#[tokio::test]
async fn with_a_live_subscription_checkout_is_refused_and_reuses_the_customer_after_cancel() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    let body = json!({"plan": "starter", "cycle": "monthly", "locale": "en"});

    let res = app.post("/billing/checkout", ANN, body.clone()).await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (409, json!("subscription_exists"))
    );

    deliver(&app, "subscription_canceled").await;
    let res = app.post("/billing/checkout", ANN, body).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["customer"], json!({"id": CUSTOMER}));
}

#[tokio::test]
async fn portal_opens_paddles_customer_portal_for_the_workspace_customer() {
    let app = signed_in().await;
    let res = app.post("/billing/portal", ANN, json!({})).await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (404, json!("no_subscription"))
    );

    deliver(&app, "subscription_created_pro_monthly").await;
    Mock::given(method("POST"))
        .and(path(format!("/customers/{CUSTOMER}/portal-sessions")))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "data": {"id": "cpls_01fake", "customer_id": CUSTOMER, "urls": {
                "general": {"overview": "https://sandbox-customer-portal.paddle.com/cpl_fake?token=pga_fake"},
                "subscriptions": []
            }}
        })))
        .mount(&app.paddle_api)
        .await;
    let res = app.post("/billing/portal", ANN, json!({})).await;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.body,
        json!({"url": "https://sandbox-customer-portal.paddle.com/cpl_fake?token=pga_fake"})
    );
}

#[tokio::test]
async fn portal_reports_paddle_outages() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(502))
        .mount(&app.paddle_api)
        .await;
    let res = app.post("/billing/portal", ANN, json!({})).await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (503, json!("payments_unavailable"))
    );
}

#[tokio::test]
async fn changing_plan_updates_paddle_and_the_entitlements_right_away() {
    let app = signed_in().await;
    let res = app
        .post(
            "/billing/subscription",
            ANN,
            json!({"plan": "pro", "cycle": "annual"}),
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (409, json!("no_subscription"))
    );

    deliver(&app, "subscription_created_pro_monthly").await;
    let mut agency: Value = serde_json::from_str(&TestApp::fixture(
        "subscription_updated_upgrade_agency_annual",
    ))
    .unwrap();
    Mock::given(method("PATCH"))
        .and(path(format!("/subscriptions/{SUB}")))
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
            json!({"plan": "agency", "cycle": "annual", "projects": 12}),
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["plan"], "agency");
    assert_eq!(res.body["entitlements"]["limits"]["projects"], 12);
    assert_eq!(changes(&app).pop().unwrap().plan, PlanId::Agency);
}

/// Our clock may run ahead of Paddle's: an event Paddle sends right after
/// our plan change can carry an `occurred_at` a few seconds before our own
/// clock. The local snapshot must not hide it as "stale".
#[tokio::test]
async fn a_paddle_event_right_after_a_plan_change_wins_despite_clock_skew() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
    let mut upgraded: Value = serde_json::from_str(&TestApp::fixture(
        "subscription_updated_upgrade_agency_annual",
    ))
    .unwrap();
    Mock::given(method("PATCH"))
        .and(path(format!("/subscriptions/{SUB}")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"data": upgraded["data"].clone()})),
        )
        .mount(&app.paddle_api)
        .await;
    let ms = |t: &str| infra_payments::paddle::parse_rfc3339_ms(t).unwrap();
    app.clock.set(ms("2027-01-05T10:00:10Z") / 1000);
    let res = app
        .post(
            "/billing/subscription",
            ANN,
            json!({"plan": "agency", "cycle": "annual", "projects": 12}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);

    // Paddle (5 s behind us) reports the proration charge failed.
    upgraded["event_id"] = json!("evt_01jfakepastdueafterchange00");
    upgraded["occurred_at"] = json!("2027-01-05T10:00:05.000000Z");
    upgraded["data"]["status"] = json!("past_due");
    let res = app.paddle_body(upgraded.to_string()).await;
    assert_eq!(res.status, 200, "{}", res.body);

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "agency");
    assert_eq!(b["subscription"]["status"], "past_due");
}

#[tokio::test]
async fn changing_to_the_current_plan_is_refused() {
    let app = signed_in().await;
    deliver(&app, "subscription_created_pro_monthly").await;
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
}

#[tokio::test]
async fn billing_routes_need_a_signed_in_user() {
    let app = signed_in().await;
    for uri in [
        "/billing/checkout",
        "/billing/portal",
        "/billing/subscription",
    ] {
        let res = app
            .request(
                "POST",
                uri,
                &[("content-type", "application/json")],
                "{}".to_owned(),
            )
            .await;
        assert_eq!(res.status, 401, "{uri}");
    }
    // Another user's Workspace is not touched by ann's purchase.
    app.workspace_of(BEN, "ws_ben", T0).await;
    deliver(&app, "subscription_created_pro_monthly").await;
    assert_eq!(app.billing(BEN).await.body["base_plan"], "free");
}

/// Sets the clock to just after `fixture` happened (signature window).
fn at_fixture_time(app: &TestApp, fixture: &str) {
    let body: Value = serde_json::from_str(&TestApp::fixture(fixture)).unwrap();
    let at = infra_payments::paddle::parse_rfc3339_ms(body["occurred_at"].as_str().unwrap())
        .unwrap()
        / 1000;
    app.clock.set(at + 2);
}

#[tokio::test]
async fn a_crash_while_announcing_does_not_drop_paddles_retry() {
    let app = signed_in().await;
    app.billing(ANN).await;
    let before = changes(&app).len();
    app.bus.stall_next(1);
    at_fixture_time(&app, "subscription_created_pro_monthly");

    // The Lambda dies while publishing (dropped future): no 2xx to Paddle.
    let crashed = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        app.paddle("subscription_created_pro_monthly"),
    )
    .await;
    assert!(crashed.is_err());

    // Paddle retries the same event: processed, not dropped as a duplicate.
    let retry = deliver(&app, "subscription_created_pro_monthly").await;
    assert_eq!(retry, json!({"status": "processed"}));
    assert_eq!(app.billing(ANN).await.body["base_plan"], "pro");
    assert_eq!(changes(&app).len(), before + 1);

    let again = deliver(&app, "subscription_created_pro_monthly").await;
    assert_eq!(again, json!({"status": "duplicate"}));
}

#[tokio::test]
async fn a_bus_outage_answers_5xx_and_paddles_retry_applies_the_event() {
    let app = signed_in().await;
    app.bus.fail_next(1);
    at_fixture_time(&app, "subscription_created_pro_monthly");

    let failed = app.paddle("subscription_created_pro_monthly").await;
    assert!(failed.status >= 500, "{}", failed.status);

    let retry = deliver(&app, "subscription_created_pro_monthly").await;
    assert_eq!(retry, json!({"status": "processed"}));
    assert_eq!(app.billing(ANN).await.body["base_plan"], "pro");
}
