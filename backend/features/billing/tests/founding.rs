//! Seam 1: founding-member offer. The first 100 paying Workspaces on an
//! annual Plan get 40% off for life: one Paddle discount applied by id at
//! checkout while seats are left; a seat is counted once per Workspace when
//! the paid Subscription arrives by webhook. Payments fake + fake clock;
//! the last case uses Paddle (wiremock + a recorded-shape fixture).

mod common;

use common::{ANN, BEN, CAROL, OP, T0, TestApp, app, app_with_fake_payments};
use infra_clock::{Clock, DAY};
use infra_payments::{
    BillingCycle, CustomerId, DiscountAmount, DiscountId, MemoryPayments, PlanPrice, Subscription,
    SubscriptionId, SubscriptionStatus, WebhookEvent, WebhookEventType,
};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

async fn setup() -> (TestApp, MemoryPayments) {
    let (app, fake) = app_with_fake_payments().await;
    app.workspace_of(ANN, "ws_ann", T0).await;
    app.workspace_of(BEN, "ws_ben", T0).await;
    app.workspace_of(CAROL, "ws_carol", T0).await;
    (app, fake)
}

async fn set_up(app: &TestApp) -> String {
    let res = app
        .send_json(
            "POST",
            "/billing/admin/founding",
            Some(OP),
            json!({"reason": "launch"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    res.body["discount_id"].as_str().unwrap().to_owned()
}

async fn offer(app: &TestApp) -> Value {
    app.get(
        "/billing/admin/founding",
        &[("authorization", "Bearer token-op")],
    )
    .await
    .body
}

fn paid(ws: &str, discount: Option<&str>) -> Subscription {
    Subscription {
        id: SubscriptionId::new(format!("sub_{ws}")),
        customer_id: CustomerId::new(format!("ctm_{ws}")),
        workspace_id: Some(ws.to_owned()),
        workspace_token: Some(common::workspace_token(ws)),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        status: SubscriptionStatus::Active,
        quantity: 1,
        current_period_ends_at: Some(T0 + 365 * DAY),
        cancel_at_period_end: false,
        discount_id: discount.map(DiscountId::new),
    }
}

/// Paddle (the fake) reports `sub` in event `event_id`.
async fn report(
    app: &TestApp,
    fake: &MemoryPayments,
    event_id: &str,
    kind: WebhookEventType,
    sub: Subscription,
) -> Value {
    let req = fake.signed_webhook(&WebhookEvent {
        id: event_id.to_owned(),
        event_type: kind,
        occurred_at_ms: app.clock.now() * 1000,
        subscription: Some(sub),
    });
    let res = app.paddle_signed(req.body, req.signature.as_deref()).await;
    assert_eq!(res.status, 200, "{}", res.body);
    res.body
}

async fn buy(app: &TestApp, fake: &MemoryPayments, ws: &str, discount: &str) -> Value {
    report(
        app,
        fake,
        &format!("evt_created_{ws}"),
        WebhookEventType::SubscriptionCreated,
        paid(ws, Some(discount)),
    )
    .await
}

async fn annual_checkout(app: &TestApp, token: &str) -> Value {
    let res = app
        .post(
            "/billing/checkout",
            token,
            json!({"plan": "pro", "cycle": "annual", "locale": "en"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    res.body
}

#[tokio::test]
async fn without_the_offer_set_up_nothing_is_applied() {
    let (app, _fake) = setup().await;
    assert_eq!(
        app.billing(ANN).await.body["founding_offer"],
        json!({"available": false, "percent_off": 40, "member": false})
    );
    assert_eq!(annual_checkout(&app, ANN).await["discount_id"], Value::Null);
    assert_eq!(
        offer(&app).await,
        json!({"set_up": false, "discount_id": null, "percent_off": 40, "limit": 100, "claimed": 0, "remaining": 100})
    );
}

#[tokio::test]
async fn setting_up_creates_one_paddle_discount_for_annual_plans_for_life() {
    let (app, fake) = setup().await;

    let id = set_up(&app).await;
    let again = set_up(&app).await;

    assert_eq!(id, again);
    let held = fake.discounts();
    assert_eq!(held.len(), 1);
    let d = &held[0];
    assert_eq!(d.id.as_str(), id);
    assert_eq!(d.amount, DiscountAmount::Percent(40));
    assert!(d.recur);
    assert_eq!(d.recurring_intervals, None, "every renewal");
    assert_eq!(d.usage_limit, Some(100));
    assert_eq!(d.expires_at, None);
    assert_eq!(
        d.restrict_to,
        ["starter", "pro", "agency"]
            .map(|p| PlanPrice::new(p, BillingCycle::Annual).unwrap())
            .to_vec()
    );
    assert_eq!(
        offer(&app).await,
        json!({"set_up": true, "discount_id": id, "percent_off": 40, "limit": 100, "claimed": 0, "remaining": 100})
    );
    let audit = infra_audit::AuditLog::new(app.db.clone())
        .list(&infra_audit::AuditQuery::all(10))
        .await
        .unwrap()
        .items;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].action, "billing.founding.set_up");
    assert_eq!(audit[0].reason.as_deref(), Some("launch"));
}

#[tokio::test]
async fn an_annual_checkout_gets_the_founding_discount_and_a_typed_code_replaces_it() {
    let (app, fake) = setup().await;
    let id = set_up(&app).await;

    assert_eq!(
        app.billing(ANN).await.body["founding_offer"],
        json!({"available": true, "percent_off": 40, "member": false})
    );
    let annual = annual_checkout(&app, ANN).await;
    assert_eq!(annual["discount_id"], id);
    assert_eq!(annual["discount_code"], Value::Null);
    assert_eq!(
        fake.checkouts().last().unwrap().discount_id,
        Some(DiscountId::new(id.clone()))
    );

    let monthly = app
        .post(
            "/billing/checkout",
            ANN,
            json!({"plan": "pro", "cycle": "monthly", "locale": "en"}),
        )
        .await;
    assert_eq!(monthly.body["discount_id"], Value::Null);

    app.send_json(
        "POST",
        "/billing/admin/discounts",
        Some(OP),
        json!({"code": "PARTNER10", "kind": "percentage", "percent": 10, "plans": [], "recur": false}),
    )
    .await;
    let with_code = app
        .post(
            "/billing/checkout",
            ANN,
            json!({"plan": "pro", "cycle": "annual", "locale": "en", "discount_code": "PARTNER10"}),
        )
        .await;
    assert_eq!(with_code.body["discount_code"], "PARTNER10");
    assert_eq!(with_code.body["discount_id"], Value::Null);

    // The founding discount's own (generated) code cannot be typed in.
    let founding_code = fake.discounts()[0].code.clone().unwrap();
    let typed = app
        .post(
            "/billing/checkout",
            ANN,
            json!({"plan": "pro", "cycle": "annual", "locale": "en", "discount_code": founding_code}),
        )
        .await;
    assert_eq!(
        (typed.status, typed.body["code"].clone()),
        (422, json!("discount_code_invalid"))
    );
}

/// 99 other Workspaces bought with the founding discount.
async fn ninety_nine_claimed(app: &TestApp, fake: &MemoryPayments, id: &str) {
    for n in 0..99 {
        buy(app, fake, &format!("ws_early_{n:02}"), id).await;
    }
    assert_eq!(offer(app).await["claimed"], 99);
}

#[tokio::test]
async fn the_hundredth_buyer_takes_the_last_seat_and_the_next_pays_the_list_price() {
    let (app, fake) = setup().await;
    let id = set_up(&app).await;
    ninety_nine_claimed(&app, &fake, &id).await;

    // At 99: still offered.
    assert_eq!(
        app.billing(ANN).await.body["founding_offer"]["available"],
        true
    );
    assert_eq!(annual_checkout(&app, ANN).await["discount_id"], id);

    buy(&app, &fake, "ws_ann", &id).await;

    assert_eq!(offer(&app).await["claimed"], 100);
    assert_eq!(offer(&app).await["remaining"], 0);
    // At 100: gone for new buyers.
    assert_eq!(
        app.billing(CAROL).await.body["founding_offer"],
        json!({"available": false, "percent_off": 40, "member": false})
    );
    assert_eq!(
        annual_checkout(&app, CAROL).await["discount_id"],
        Value::Null
    );
    // The 100th keeps it for life.
    assert_eq!(
        app.billing(ANN).await.body["founding_offer"],
        json!({"available": true, "percent_off": 40, "member": true})
    );
}

#[tokio::test]
async fn two_purchases_racing_for_the_last_seat_never_count_past_the_limit() {
    let (app, fake) = setup().await;
    let id = set_up(&app).await;
    ninety_nine_claimed(&app, &fake, &id).await;
    // Both opened their checkout while one seat was left.
    assert_eq!(annual_checkout(&app, ANN).await["discount_id"], id);
    assert_eq!(annual_checkout(&app, BEN).await["discount_id"], id);

    let (a, b) = tokio::join!(
        buy(&app, &fake, "ws_ann", &id),
        buy(&app, &fake, "ws_ben", &id)
    );

    assert_eq!(
        (a["status"].clone(), b["status"].clone()),
        (json!("processed"), json!("processed"))
    );
    // Both Plans apply, but the counter is a hard cap: one seat, not 101.
    assert_eq!(offer(&app).await["claimed"], 100);
    assert_eq!(offer(&app).await["remaining"], 0);
    assert_eq!(app.billing(ANN).await.body["plan"], "pro");
    assert_eq!(app.billing(BEN).await.body["plan"], "pro");
    let ann = app.billing(ANN).await.body["founding_offer"]["member"] == json!(true);
    let ben = app.billing(BEN).await.body["founding_offer"]["member"] == json!(true);
    assert!(ann ^ ben, "exactly one seat: ann {ann}, ben {ben}");
    assert_eq!(
        annual_checkout(&app, CAROL).await["discount_id"],
        Value::Null
    );
}

#[tokio::test]
async fn webhook_retries_and_later_updates_never_count_a_seat_twice() {
    let (app, fake) = setup().await;
    let id = set_up(&app).await;

    assert_eq!(buy(&app, &fake, "ws_ann", &id).await["status"], "processed");
    assert_eq!(buy(&app, &fake, "ws_ann", &id).await["status"], "duplicate");
    // Concurrent redeliveries of another event, then a renewal update.
    app.clock.advance(60);
    let renewal = |n: u32| {
        report(
            &app,
            &fake,
            "evt_updated_ws_ann",
            WebhookEventType::SubscriptionUpdated,
            Subscription {
                current_period_ends_at: Some(T0 + 365 * DAY + i64::from(n)),
                ..paid("ws_ann", Some(&id))
            },
        )
    };
    tokio::join!(renewal(1), renewal(1));
    app.clock.advance(60);
    report(
        &app,
        &fake,
        "evt_updated_2_ws_ann",
        WebhookEventType::SubscriptionUpdated,
        Subscription {
            cancel_at_period_end: true,
            ..paid("ws_ann", Some(&id))
        },
    )
    .await;

    assert_eq!(offer(&app).await["claimed"], 1);
}

#[tokio::test]
async fn purchases_without_the_founding_discount_do_not_count() {
    let (app, fake) = setup().await;
    let id = set_up(&app).await;
    report(
        &app,
        &fake,
        "e1",
        WebhookEventType::SubscriptionCreated,
        paid("ws_a", None),
    )
    .await;
    report(
        &app,
        &fake,
        "e2",
        WebhookEventType::SubscriptionCreated,
        paid("ws_b", Some("dsc_other")),
    )
    .await;
    report(
        &app,
        &fake,
        "e3",
        WebhookEventType::SubscriptionCanceled,
        Subscription {
            status: SubscriptionStatus::Canceled,
            ..paid("ws_c", Some(&id))
        },
    )
    .await;
    assert_eq!(offer(&app).await["claimed"], 0);
}

#[tokio::test]
async fn a_paddle_subscription_with_the_founding_discount_claims_a_seat() {
    let app = app().await;
    app.workspace_of(ANN, "ws_ann", T0).await;
    Mock::given(method("POST"))
        .and(path("/discounts"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "data": {
                "id": "dsc_01jfakefoundingmember00000", "status": "active",
                "description": "Founding member", "enabled_for_checkout": true,
                "code": "Q7ZK2M9XWD", "type": "percentage", "mode": "standard", "amount": "40",
                "currency_code": null, "recur": true, "maximum_recurring_intervals": null,
                "usage_limit": 100, "times_used": 0,
                "restrict_to": ["pri_starter_y", "pri_pro_y", "pri_agency_y", "pri_extra_y", "pri_bulk_y"],
                "expires_at": null, "custom_data": null, "discount_group_id": null, "import_meta": null,
                "created_at": "2027-01-01T00:00:00.000000Z", "updated_at": "2027-01-01T00:00:00.000000Z"
            },
            "meta": {"request_id": "r1"}
        })))
        .expect(1)
        .mount(&app.paddle_api)
        .await;
    assert_eq!(set_up(&app).await, "dsc_01jfakefoundingmember00000");

    // 2027-01-02T09:00:00Z, when the fixture happened.
    app.clock.set(T0 + DAY + 9 * 3600 + 2);
    let res = app.paddle("subscription_created_founding_pro_annual").await;

    assert_eq!(res.body, json!({"status": "processed"}));
    assert_eq!(offer(&app).await["claimed"], 1);
    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "pro");
    assert_eq!(b["subscription"]["cycle"], "annual");
    assert_eq!(b["founding_offer"]["member"], true);
}
