//! Seam 1: Discount Codes. The operator creates, edits and expires codes in
//! the payments fake (Paddle stand-in, source of truth); buyers redeem them
//! at checkout. Fake clock for expiry.

mod common;

use common::{ANN, BEN, OP, T0, TestApp, app_with_fake_payments};
use infra_clock::DAY;
use infra_payments::{BillingCycle, DiscountAmount, MemoryPayments, PlanPrice};
use serde_json::{Value, json};

const WS: &str = "ws_ann";

async fn setup() -> (TestApp, MemoryPayments) {
    let (app, fake) = app_with_fake_payments().await;
    app.workspace_of(ANN, WS, T0).await;
    (app, fake)
}

fn welcome() -> Value {
    json!({
        "code": "welcome20",
        "description": "Launch offer",
        "kind": "percentage",
        "percent": 20,
        "plans": [{"plan": "pro", "cycle": "annual"}, {"plan": "agency", "cycle": "annual"}],
        "expires_at": T0 + 30 * DAY,
        "usage_limit": 50,
        "recur": true,
        "recurring_intervals": 3,
        "regions_note": "LATAM",
        "reason": "launch campaign"
    })
}

async fn create(app: &TestApp, body: Value) -> common::Res {
    app.send_json("POST", "/billing/admin/discounts", Some(OP), body)
        .await
}

async fn checkout(app: &TestApp, plan: &str, cycle: &str, code: &str) -> common::Res {
    app.post(
        "/billing/checkout",
        ANN,
        json!({"plan": plan, "cycle": cycle, "locale": "en", "discount_code": code}),
    )
    .await
}

#[tokio::test]
async fn the_operator_creates_a_code_in_paddle_and_sees_it_listed() {
    let (app, fake) = setup().await;

    let res = create(&app, welcome()).await;

    assert_eq!(res.status, 201, "{}", res.body);
    let id = res.body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        res.body,
        json!({
            "id": id, "code": "WELCOME20", "description": "Launch offer",
            "kind": "percentage", "percent": 20, "amount_cents": null, "currency": null,
            "plans": [{"plan": "pro", "cycle": "annual"}, {"plan": "agency", "cycle": "annual"}],
            "expires_at": T0 + 30 * DAY, "usage_limit": 50, "times_used": 0,
            "recur": true, "recurring_intervals": 3, "regions_note": "LATAM",
            "status": "active", "created_at": T0, "updated_at": T0,
            "created_by": {"id": "user_op", "email": "op@watchdog.example"}
        })
    );
    // Paddle (the fake) holds it, restricted to the Plans' prices.
    let held = fake.discounts();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].code.as_deref(), Some("WELCOME20"));
    assert_eq!(held[0].amount, DiscountAmount::Percent(20));
    assert_eq!(
        held[0].restrict_to,
        vec![
            PlanPrice::new("pro", BillingCycle::Annual).unwrap(),
            PlanPrice::new("agency", BillingCycle::Annual).unwrap()
        ]
    );
    assert_eq!(held[0].note.as_deref(), Some("LATAM"));

    let list = app
        .get(
            "/billing/admin/discounts",
            &[("authorization", "Bearer token-op")],
        )
        .await;
    assert_eq!(list.status, 200);
    assert_eq!(list.body["items"][0], res.body);
    assert_eq!(list.body["next_cursor"], Value::Null);

    let audit = infra_audit::AuditLog::new(app.db.clone())
        .list(&infra_audit::AuditQuery::all(10))
        .await
        .unwrap()
        .items;
    assert_eq!(audit[0].action, "billing.discount.created");
    assert_eq!(audit[0].target, "discount.WELCOME20");
    assert_eq!(audit[0].workspace_id, None);
    assert_eq!(audit[0].reason.as_deref(), Some("launch campaign"));
    assert_eq!(audit[0].after["percent"], 20);
}

#[tokio::test]
async fn a_flat_code_for_all_plans_takes_usd_cents() {
    let (app, fake) = setup().await;
    let res = create(
        &app,
        json!({"code": "SAVE5", "kind": "flat", "amount_cents": 500, "plans": [], "recur": false}),
    )
    .await;
    assert_eq!(res.status, 201, "{}", res.body);
    assert_eq!(res.body["amount_cents"], 500);
    assert_eq!(res.body["currency"], "USD");
    assert_eq!(res.body["description"], "Discount Code SAVE5");
    assert_eq!(
        fake.discounts()[0].amount,
        DiscountAmount::Flat {
            cents: 500,
            currency: "USD".to_owned()
        }
    );
    assert!(fake.discounts()[0].restrict_to.is_empty());
}

#[tokio::test]
async fn bad_input_is_refused_with_a_code_and_nothing_reaches_paddle() {
    let (app, fake) = setup().await;
    let with = |patch: Value| {
        let mut b = welcome();
        for (k, v) in patch.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    };
    let cases = [
        (with(json!({"code": "bad code!"})), "invalid_code"),
        (with(json!({"code": ""})), "invalid_code"),
        (with(json!({"code": "A".repeat(33)})), "invalid_code"),
        (with(json!({"percent": 0})), "invalid_amount"),
        (with(json!({"percent": 101})), "invalid_amount"),
        (with(json!({"kind": "flat"})), "invalid_amount"),
        (with(json!({"kind": "bogus"})), "invalid_discount"),
        (with(json!({"expires_at": T0})), "invalid_expiry"),
        (
            with(json!({"plans": [{"plan": "free", "cycle": "annual"}]})),
            "invalid_plans",
        ),
        (
            with(json!({"plans": [{"plan": "gold", "cycle": "annual"}]})),
            "invalid_plans",
        ),
        (with(json!({"usage_limit": 0})), "invalid_usage_limit"),
        (
            with(json!({"regions_note": "x".repeat(201)})),
            "invalid_discount",
        ),
        (with(json!({"reason": "x".repeat(501)})), "reason_too_long"),
        (with(json!({"unknown": 1})), "invalid_discount"),
    ];
    for (body, code) in cases {
        let res = create(&app, body).await;
        assert_eq!((res.status, res.body["code"].as_str()), (400, Some(code)));
    }
    assert!(fake.discounts().is_empty());
}

#[tokio::test]
async fn a_code_in_use_in_any_case_is_refused() {
    let (app, _fake) = setup().await;
    assert_eq!(create(&app, welcome()).await.status, 201);
    let mut again = welcome();
    again["code"] = json!("Welcome20");
    let res = create(&app, again).await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (409, json!("code_exists"))
    );
}

#[tokio::test]
async fn the_operator_edits_a_code_and_the_change_is_audited() {
    let (app, fake) = setup().await;
    let id = create(&app, welcome()).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.days(1);
    let mut edit = welcome();
    edit["percent"] = json!(25);
    edit["plans"] = json!([]);
    edit["reason"] = json!("better offer");

    let res = app
        .send_json(
            "PUT",
            &format!("/billing/admin/discounts/{id}"),
            Some(OP),
            edit,
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["percent"], 25);
    assert_eq!(res.body["plans"], json!([]));
    assert_eq!(res.body["updated_at"], T0 + DAY);
    assert_eq!(res.body["created_by"]["email"], "op@watchdog.example");
    assert_eq!(fake.discounts()[0].amount, DiscountAmount::Percent(25));
    let audit = infra_audit::AuditLog::new(app.db.clone())
        .list(&infra_audit::AuditQuery::all(10))
        .await
        .unwrap()
        .items;
    assert_eq!(audit[0].action, "billing.discount.updated");
    assert_eq!(audit[0].before["percent"], 20);
    assert_eq!(audit[0].after["percent"], 25);

    // A use limit below what was already used is refused.
    fake.redeem_discount(&fake.discounts()[0].id);
    fake.redeem_discount(&fake.discounts()[0].id);
    let mut low = welcome();
    low["usage_limit"] = json!(1);
    let res = app
        .send_json(
            "PUT",
            &format!("/billing/admin/discounts/{id}"),
            Some(OP),
            low,
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (400, json!("invalid_usage_limit"))
    );
}

#[tokio::test]
async fn renaming_to_another_codes_name_is_refused() {
    let (app, _fake) = setup().await;
    create(&app, welcome()).await;
    let mut other = welcome();
    other["code"] = json!("SPRING");
    let id = create(&app, other.clone()).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    other["code"] = json!("welcome20");
    let res = app
        .send_json(
            "PUT",
            &format!("/billing/admin/discounts/{id}"),
            Some(OP),
            other,
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (409, json!("code_exists"))
    );
}

#[tokio::test]
async fn an_expired_code_is_refused_at_checkout_and_expiring_twice_changes_nothing() {
    let (app, _fake) = setup().await;
    let id = create(&app, welcome()).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        checkout(&app, "pro", "annual", "WELCOME20").await.status,
        200
    );

    let uri = format!("/billing/admin/discounts/{id}/expire");
    let res = app
        .send_json("POST", &uri, Some(OP), json!({"reason": "campaign over"}))
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["status"], "expired");
    let again = app.send_json("POST", &uri, Some(OP), json!({})).await;
    assert_eq!(again.body["status"], "expired");

    let audit = infra_audit::AuditLog::new(app.db.clone())
        .list(&infra_audit::AuditQuery::all(10))
        .await
        .unwrap()
        .items;
    let expired: Vec<_> = audit
        .iter()
        .filter(|e| e.action == "billing.discount.expired")
        .collect();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].reason.as_deref(), Some("campaign over"));

    let res = checkout(&app, "pro", "annual", "WELCOME20").await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (422, json!("discount_code_expired"))
    );
}

#[tokio::test]
async fn a_valid_code_goes_to_paddle_checkout_as_typed_in_any_case() {
    let (app, fake) = setup().await;
    create(&app, welcome()).await;

    let res = checkout(&app, "pro", "annual", "  welcome20 ").await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["discount_code"], "WELCOME20");
    assert_eq!(res.body["discount_id"], Value::Null);
    assert_eq!(
        fake.checkouts().last().unwrap().discount_code.as_deref(),
        Some("WELCOME20")
    );
}

#[tokio::test]
async fn unknown_past_date_used_up_and_wrong_plan_codes_get_their_own_error() {
    let (app, fake) = setup().await;
    create(&app, welcome()).await;
    let mut once = welcome();
    once["code"] = json!("ONCE");
    once["usage_limit"] = json!(1);
    once["plans"] = json!([]);
    once["expires_at"] = Value::Null;
    create(&app, once).await;
    fake.redeem_discount(&fake.discounts()[1].id);

    let err = |r: common::Res| (r.status, r.body["code"].as_str().unwrap_or("").to_owned());
    let code = |c: &str| (422, c.to_owned());
    assert_eq!(
        err(checkout(&app, "pro", "annual", "NOPE").await),
        code("discount_code_invalid")
    );
    assert_eq!(
        err(checkout(&app, "pro", "annual", "no-pe!").await),
        code("discount_code_invalid")
    );
    assert_eq!(
        err(checkout(&app, "pro", "annual", "ONCE").await),
        code("discount_code_used_up")
    );
    assert_eq!(
        err(checkout(&app, "pro", "monthly", "WELCOME20").await),
        code("discount_code_not_applicable")
    );
    assert_eq!(
        err(checkout(&app, "starter", "annual", "WELCOME20").await),
        code("discount_code_not_applicable")
    );

    // Past its date (fake clock): expired.
    app.days(31);
    assert_eq!(
        err(checkout(&app, "pro", "annual", "WELCOME20").await),
        code("discount_code_expired")
    );
    let auth = [("authorization", "Bearer token-op")];
    for (d, status) in fake.discounts().iter().zip(["expired", "used_up"]) {
        let one = app
            .get(&format!("/billing/admin/discounts/{}", d.id), &auth)
            .await;
        assert_eq!(one.body["status"], status);
    }
    // Nothing was handed to Paddle.
    assert!(fake.checkouts().is_empty());
}

#[tokio::test]
async fn an_empty_code_is_no_code() {
    let (app, _fake) = setup().await;
    let res = checkout(&app, "pro", "monthly", "  ").await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["discount_code"], Value::Null);
}

#[tokio::test]
async fn reading_one_code_refreshes_its_use_count_from_paddle() {
    let (app, fake) = setup().await;
    let id = create(&app, welcome()).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fake.redeem_discount(&fake.discounts()[0].id);
    let auth = [("authorization", "Bearer token-op")];

    let one = app
        .get(&format!("/billing/admin/discounts/{id}"), &auth)
        .await;

    assert_eq!(one.body["times_used"], 1);
    let list = app.get("/billing/admin/discounts", &auth).await;
    assert_eq!(list.body["items"][0]["times_used"], 1);
    let missing = app.get("/billing/admin/discounts/dsc_nope", &auth).await;
    assert_eq!(
        (missing.status, missing.body["code"].clone()),
        (404, json!("not_found"))
    );
    let res = app
        .send_json(
            "PUT",
            "/billing/admin/discounts/dsc_nope",
            Some(OP),
            welcome(),
        )
        .await;
    assert_eq!(res.status, 404);
    let res = app
        .send_json(
            "POST",
            "/billing/admin/discounts/dsc_nope/expire",
            Some(OP),
            json!({}),
        )
        .await;
    assert_eq!(res.status, 404);
}

#[tokio::test]
async fn the_list_pages_newest_first() {
    let (app, _fake) = setup().await;
    for code in ["FIRST", "SECOND", "THIRD"] {
        let mut b = welcome();
        b["code"] = json!(code);
        create(&app, b).await;
        app.clock.advance(60);
    }
    let auth = [("authorization", "Bearer token-op")];
    let p1 = app.get("/billing/admin/discounts?limit=2", &auth).await;
    let codes = |r: &common::Res| -> Vec<String> {
        r.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["code"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(codes(&p1), vec!["THIRD", "SECOND"]);
    let cursor = p1.body["next_cursor"].as_str().unwrap();
    let p2 = app
        .get(
            &format!("/billing/admin/discounts?limit=2&cursor={cursor}"),
            &auth,
        )
        .await;
    assert_eq!(codes(&p2), vec!["FIRST"]);
    // Bad cursors: not base64url, not UTF-8 inside, or well formed but not
    // one this list handed out. All are 400, never 500.
    for bad in [
        "?limit=0",
        "?limit=101",
        "?cursor=zz",
        "?cursor=%25%25",
        "?cursor=_w8",
        "?cursor=eyJ4IjoxfQ",
        "?cursor=ff",
        "?cursor=7b2278223a317d",
        "?other=1",
    ] {
        let res = app
            .get(&format!("/billing/admin/discounts{bad}"), &auth)
            .await;
        assert_eq!(
            (res.status, res.body["code"].clone()),
            (400, json!("invalid_query")),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn only_admins_reach_discount_and_founding_routes() {
    let (app, fake) = setup().await;
    let routes = [
        ("GET", "/billing/admin/discounts"),
        ("POST", "/billing/admin/discounts"),
        ("GET", "/billing/admin/discounts/dsc_1"),
        ("PUT", "/billing/admin/discounts/dsc_1"),
        ("POST", "/billing/admin/discounts/dsc_1/expire"),
        ("GET", "/billing/admin/founding"),
        ("POST", "/billing/admin/founding"),
    ];
    for (method, uri) in routes {
        let anon = app.send_json(method, uri, None, welcome()).await;
        assert_eq!(
            (anon.status, anon.body["code"].clone()),
            (401, json!("unauthorized")),
            "{uri}"
        );
        let user = app.send_json(method, uri, Some(BEN), welcome()).await;
        assert_eq!(
            (user.status, user.body["code"].clone()),
            (403, json!("forbidden")),
            "{uri}"
        );
    }
    assert!(fake.discounts().is_empty());
}
