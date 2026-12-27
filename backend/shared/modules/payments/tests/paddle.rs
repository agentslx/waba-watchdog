//! Paddle specifics beyond the shared contract: Agency WABA tiers as
//! quantities, checkout locales, signature tolerance and rotation, API
//! headers and errors (wiremock).

mod support;

use infra_payments::paddle::{PriceBook, signature_header};
use infra_payments::{
    BillingCycle, CheckoutItem, CheckoutRequest, Error, PaymentProvider, SubscriptionChange,
    SubscriptionId, WebhookRequest,
};
use serde_json::json;
use support::{T0, WEBHOOK_SECRET, paddle_with_server};
use wiremock::matchers::{body_json, body_partial_json, header, method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

fn request(plan: &str, cycle: BillingCycle, quantity: u32) -> CheckoutRequest {
    CheckoutRequest {
        workspace_id: "ws_1".to_owned(),
        workspace_token: "tok_ws_1".to_owned(),
        plan: plan.to_owned(),
        cycle,
        quantity,
        price_band: None,
        customer_email: "ann@acme.example".to_owned(),
        customer_id: None,
        discount_code: None,
        discount_id: None,
        locale: "en".to_owned(),
        return_url: "https://app.example/plan/".to_owned(),
    }
}

fn items(list: &[(&str, u32)]) -> Vec<CheckoutItem> {
    list.iter()
        .map(|(p, q)| CheckoutItem {
            price_id: (*p).to_owned(),
            quantity: *q,
        })
        .collect()
}

#[tokio::test]
async fn agency_is_a_base_price_plus_extra_and_bulk_waba_quantities() {
    let (p, _s, _c) = paddle_with_server().await;
    let m = BillingCycle::Monthly;
    let checkout = |n| p.create_checkout(&request("agency", m, n)).map(|c| c.items);
    assert_eq!(checkout(10).unwrap(), items(&[("pri_agency_m", 1)]));
    assert_eq!(
        checkout(12).unwrap(),
        items(&[("pri_agency_m", 1), ("pri_extra_m", 2)])
    );
    assert_eq!(
        checkout(50).unwrap(),
        items(&[("pri_agency_m", 1), ("pri_extra_m", 40)])
    );
    // From the 51st WABA on, the bulk price.
    assert_eq!(
        checkout(51).unwrap(),
        items(&[("pri_agency_m", 1), ("pri_extra_m", 40), ("pri_bulk_m", 1)])
    );
    let annual = p
        .create_checkout(&request("agency", BillingCycle::Annual, 60))
        .unwrap();
    assert_eq!(
        annual.items,
        items(&[("pri_agency_y", 1), ("pri_extra_y", 40), ("pri_bulk_y", 10)])
    );
    assert!(matches!(checkout(9), Err(Error::Invalid(_))));
}

#[tokio::test]
async fn non_agency_plans_have_one_unit() {
    let (p, _s, _c) = paddle_with_server().await;
    assert!(matches!(
        p.create_checkout(&request("pro", BillingCycle::Monthly, 2)),
        Err(Error::Invalid(_))
    ));
}

#[tokio::test]
async fn checkout_locale_maps_app_locales_to_paddle_codes() {
    let (p, _s, _c) = paddle_with_server().await;
    let locale = |tag: &str| {
        p.create_checkout(&CheckoutRequest {
            locale: tag.to_owned(),
            ..request("pro", BillingCycle::Monthly, 1)
        })
        .unwrap()
        .locale
    };
    assert_eq!(locale("en").as_deref(), Some("en"));
    assert_eq!(locale("es-419").as_deref(), Some("es"));
    assert_eq!(locale("pt-BR").as_deref(), Some("pt-BR"));
    assert_eq!(locale("zh-CN").as_deref(), Some("zh-Hans"));
    // No Paddle checkout in Vietnamese or Indonesian: browser default.
    assert_eq!(locale("vi"), None);
    assert_eq!(locale("id"), None);
}

#[test]
fn price_book_needs_every_price() {
    assert!(PriceBook::parse(support::PRICES).is_ok());
    assert!(PriceBook::parse("pro_monthly=pri_1").is_err());
    let unknown = format!("{},gold_monthly=pri_x", support::PRICES);
    assert!(PriceBook::parse(&unknown).is_err());
}

#[test]
fn price_book_band_keys_need_a_short_lowercase_band_and_unique_ids() {
    let with = |extra: &str| PriceBook::parse(&format!("{},{extra}", support::PRICES));
    assert!(with("pro_monthly_c=pri_pro_m_c").is_ok());
    assert!(with("agency_extra_waba_annual_c2=pri_x").is_ok());
    for bad in [
        "pro_monthly_C=pri_x",
        "pro_monthly_=pri_x",
        "pro_monthly_toolongband=pri_x",
        "pro_monthlyb=pri_x",
        // Same key twice, or one price id for two keys.
        "pro_monthly_b=pri_other",
        "pro_monthly_c=pri_pro_m",
    ] {
        assert!(with(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_price_band_prices_checkouts_and_changes_with_its_own_ids() {
    let (p, server, _c) = paddle_with_server().await;
    let band = Some(support::BAND.to_owned());
    let m = BillingCycle::Monthly;
    let banded = |plan: &str, cycle, n| {
        p.create_checkout(&CheckoutRequest {
            price_band: band.clone(),
            ..request(plan, cycle, n)
        })
        .map(|c| c.items)
    };
    assert_eq!(banded("pro", m, 1).unwrap(), items(&[("pri_pro_m_b", 1)]));
    assert_eq!(
        banded("agency", BillingCycle::Annual, 51).unwrap(),
        items(&[
            ("pri_agency_y_b", 1),
            ("pri_extra_y_b", 40),
            ("pri_bulk_y_b", 1)
        ])
    );
    // Band `b` has no Starter monthly price; band `c` none at all.
    assert!(matches!(banded("starter", m, 1), Err(Error::Invalid(_))));
    assert!(p.offers("starter", BillingCycle::Annual, Some("b")));
    assert!(!p.offers("starter", m, Some("b")));
    assert!(p.offers("starter", m, None));
    assert!(p.offers("agency", m, Some("b")));
    assert!(!p.offers("pro", m, Some("c")));
    assert!(!p.offers("scale", m, None));

    Mock::given(method("PATCH"))
        .and(path("/subscriptions/sub_1"))
        .and(body_partial_json(
            json!({"items": [{"price_id": "pri_pro_y_b", "quantity": 1}]}),
        ))
        .respond_with(ResponseTemplate::new(500))
        .expect(1)
        .mount(&server)
        .await;
    let change = SubscriptionChange {
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        quantity: 1,
        price_band: band.clone(),
    };
    let sub = SubscriptionId::new("sub_1");
    assert!(matches!(
        p.change_subscription(&sub, &change).await,
        Err(Error::Backend(_))
    ));
    let missing = SubscriptionChange {
        price_band: Some("c".to_owned()),
        ..change
    };
    assert!(matches!(
        p.change_subscription(&sub, &missing).await,
        Err(Error::Invalid(_))
    ));
}

#[tokio::test]
async fn a_webhook_with_a_band_price_reads_as_its_plan() {
    let (p, _s, _c) = paddle_with_server().await;
    let event = infra_payments::WebhookEvent {
        id: "evt_b".to_owned(),
        event_type: infra_payments::WebhookEventType::SubscriptionCreated,
        occurred_at_ms: T0 * 1000,
        subscription: Some(infra_payments::Subscription {
            id: SubscriptionId::new("sub_b"),
            customer_id: infra_payments::CustomerId::new("ctm_b"),
            workspace_id: Some("ws_1".to_owned()),
            workspace_token: None,
            plan: "agency".to_owned(),
            cycle: BillingCycle::Annual,
            status: infra_payments::SubscriptionStatus::Active,
            quantity: 12,
            current_period_ends_at: None,
            cancel_at_period_end: false,
            discount_id: None,
        }),
    };
    let mut body: serde_json::Value = serde_json::from_str(&support::webhook_body(&event)).unwrap();
    for item in body["data"]["items"].as_array_mut().unwrap() {
        let id = item["price"]["id"].as_str().unwrap().to_owned();
        item["price"]["id"] = json!(format!("{id}_b"));
    }
    let body = body.to_string();
    let got = p
        .verify_webhook(&WebhookRequest {
            signature: Some(signature_header(WEBHOOK_SECRET, T0, &body)),
            body,
        })
        .unwrap();
    assert_eq!(got.subscription, event.subscription);
}

fn body() -> String {
    json!({
        "event_id": "evt_01", "event_type": "transaction.completed",
        "occurred_at": "2027-01-01T00:00:00.123456Z", "notification_id": "ntf_01",
        "data": {"id": "txn_01"}
    })
    .to_string()
}

#[tokio::test]
async fn signature_inside_the_tolerance_is_accepted_outside_rejected() {
    let (p, _s, clock) = paddle_with_server().await;
    let at = |ts: i64| WebhookRequest {
        signature: Some(signature_header(WEBHOOK_SECRET, ts, &body())),
        body: body(),
    };
    let ok = p.verify_webhook(&at(T0 - 299)).unwrap();
    assert_eq!(ok.occurred_at_ms, T0 * 1000 + 123);
    assert!(ok.subscription.is_none());
    assert!(matches!(
        p.verify_webhook(&at(T0 - 301)),
        Err(Error::InvalidSignature)
    ));
    assert!(matches!(
        p.verify_webhook(&at(T0 + 301)),
        Err(Error::InvalidSignature)
    ));
    clock.advance(600);
    assert!(matches!(
        p.verify_webhook(&at(T0)),
        Err(Error::InvalidSignature)
    ));
}

#[tokio::test]
async fn an_extreme_signature_timestamp_is_rejected_without_overflow() {
    let (p, _s, _c) = paddle_with_server().await;
    for ts in [i64::MIN, i64::MAX] {
        let req = WebhookRequest {
            signature: Some(signature_header(WEBHOOK_SECRET, ts, &body())),
            body: body(),
        };
        assert!(matches!(
            p.verify_webhook(&req),
            Err(Error::InvalidSignature)
        ));
    }
}

#[tokio::test]
async fn any_h1_may_match_during_secret_rotation() {
    let (p, _s, _c) = paddle_with_server().await;
    let good = signature_header(WEBHOOK_SECRET, T0, &body());
    let h1 = good.split("h1=").nth(1).unwrap();
    let rotated = format!("ts={T0};h1={};h1={h1}", "0".repeat(64));
    let req = WebhookRequest {
        signature: Some(rotated),
        body: body(),
    };
    assert!(p.verify_webhook(&req).is_ok());
}

#[tokio::test]
async fn wrong_secret_or_garbage_header_is_rejected() {
    let (p, _s, _c) = paddle_with_server().await;
    for sig in [
        signature_header("pdl_ntfset_other", T0, &body()),
        "garbage".to_owned(),
        format!("ts={T0}"),
        format!("ts=abc;h1={}", "0".repeat(64)),
        format!("ts={T0};h1=zz"),
    ] {
        let req = WebhookRequest {
            signature: Some(sig.clone()),
            body: body(),
        };
        assert!(
            matches!(p.verify_webhook(&req), Err(Error::InvalidSignature)),
            "{sig}"
        );
    }
}

#[tokio::test]
async fn signed_but_unreadable_body_is_malformed() {
    let (p, _s, _c) = paddle_with_server().await;
    let unknown_price = json!({
        "event_id": "evt_02", "event_type": "subscription.created",
        "occurred_at": "2027-01-01T00:00:00Z", "notification_id": "ntf_02",
        "data": {
            "id": "sub_1", "status": "active", "customer_id": "ctm_1",
            "items": [{"quantity": 1, "price": {"id": "pri_other", "billing_cycle": {"interval": "month", "frequency": 1}}}],
            "custom_data": null, "current_billing_period": null, "scheduled_change": null
        }
    })
    .to_string();
    for b in ["not json".to_owned(), unknown_price] {
        let req = WebhookRequest {
            signature: Some(signature_header(WEBHOOK_SECRET, T0, &b)),
            body: b,
        };
        assert!(matches!(p.verify_webhook(&req), Err(Error::Malformed(_))));
    }
}

#[tokio::test]
async fn api_calls_send_the_key_and_version_and_change_prorates_now() {
    let (p, server, _c) = paddle_with_server().await;
    let sub = infra_payments::Subscription {
        id: SubscriptionId::new("sub_1"),
        customer_id: infra_payments::CustomerId::new("ctm_1"),
        workspace_id: Some("ws_1".to_owned()),
        workspace_token: Some("tok_ws_1".to_owned()),
        plan: "agency".to_owned(),
        cycle: BillingCycle::Monthly,
        status: infra_payments::SubscriptionStatus::Active,
        quantity: 11,
        current_period_ends_at: None,
        cancel_at_period_end: false,
        discount_id: None,
    };
    Mock::given(method("PATCH"))
        .and(path("/subscriptions/sub_1"))
        .and(header("authorization", "Bearer pdl_sdbx_apikey_fake"))
        .and(header("paddle-version", "1"))
        .and(body_partial_json(json!({
            "proration_billing_mode": "prorated_immediately",
            "items": [{"price_id": "pri_agency_m", "quantity": 1}, {"price_id": "pri_extra_m", "quantity": 1}]
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"data": support::subscription_json(&sub)})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let got = p
        .change_subscription(
            &SubscriptionId::new("sub_1"),
            &SubscriptionChange {
                plan: "agency".to_owned(),
                cycle: BillingCycle::Monthly,
                quantity: 11,
                price_band: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(got, sub);
}

fn founding_draft() -> infra_payments::DiscountDraft {
    infra_payments::DiscountDraft {
        code: None,
        description: "Founding member".to_owned(),
        amount: infra_payments::DiscountAmount::Percent(40),
        recur: true,
        recurring_intervals: None,
        usage_limit: Some(100),
        restrict_to: vec![
            infra_payments::PlanPrice::new("pro", BillingCycle::Annual).unwrap(),
            infra_payments::PlanPrice::new("agency", BillingCycle::Annual).unwrap(),
        ],
        expires_at: Some(T0 + 86_400),
        note: Some("first 100".to_owned()),
    }
}

fn discount_response(body: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(json!({"data": body, "meta": {"request_id": "r"}}))
}

#[tokio::test]
async fn a_discount_is_created_with_paddle_fields_and_plan_prices() {
    let (p, server, _c) = paddle_with_server().await;
    let mut stored = json!({
        "id": "dsc_01jfakefounding00000000000", "status": "active",
        "description": "Founding member", "enabled_for_checkout": true,
        "code": "R4ND0MC0DE", "type": "percentage", "mode": "standard", "amount": "40",
        "currency_code": null, "recur": true, "maximum_recurring_intervals": null,
        "usage_limit": 100, "times_used": 3,
        "restrict_to": ["pri_pro_y", "pri_agency_y", "pri_extra_y", "pri_bulk_y", "pro_01someproduct"],
        "expires_at": "2027-01-02T00:00:00Z", "custom_data": {"note": "first 100"},
        "discount_group_id": null, "import_meta": null,
        "created_at": "2027-01-01T00:00:00.000000Z", "updated_at": "2027-01-01T00:00:00.000000Z"
    });
    Mock::given(method("POST"))
        .and(path("/discounts"))
        .and(header("authorization", "Bearer pdl_sdbx_apikey_fake"))
        .and(body_json(json!({
            "description": "Founding member",
            "enabled_for_checkout": true,
            "type": "percentage",
            "amount": "40",
            "currency_code": null,
            "recur": true,
            "maximum_recurring_intervals": null,
            "usage_limit": 100,
            "restrict_to": [
                "pri_pro_y", "pri_pro_y_b",
                "pri_agency_y", "pri_extra_y", "pri_bulk_y",
                "pri_agency_y_b", "pri_extra_y_b", "pri_bulk_y_b"
            ],
            "expires_at": "2027-01-02T00:00:00Z",
            "custom_data": {"note": "first 100"}
        })))
        .respond_with(discount_response(stored.clone()))
        .expect(1)
        .mount(&server)
        .await;
    let d = p.create_discount(&founding_draft()).await.unwrap();
    assert_eq!(d.code.as_deref(), Some("R4ND0MC0DE"));
    assert_eq!(d.times_used, 3);
    assert_eq!(d.restrict_to, founding_draft().restrict_to);
    assert_eq!(d.expires_at, Some(T0 + 86_400));

    // A fractional percentage set in the dashboard is rounded; flat amounts
    // keep cents and currency.
    stored["amount"] = json!("12.5");
    stored["restrict_to"] = json!(null);
    Mock::given(method("GET"))
        .and(path("/discounts/dsc_frac"))
        .respond_with(discount_response(stored.clone()))
        .mount(&server)
        .await;
    let d = p
        .get_discount(&infra_payments::DiscountId::new("dsc_frac"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d.amount, infra_payments::DiscountAmount::Percent(13));
    assert!(d.restrict_to.is_empty());
}

#[tokio::test]
async fn a_flat_discount_sends_cents_and_currency_and_a_code() {
    let (p, server, _c) = paddle_with_server().await;
    Mock::given(method("POST"))
        .and(path("/discounts"))
        .and(body_partial_json(json!({
            "type": "flat", "amount": "500", "currency_code": "USD", "code": "SAVE5",
            "recur": false, "maximum_recurring_intervals": null, "restrict_to": null,
            "expires_at": null, "custom_data": null, "usage_limit": null
        })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {"type": "request_error", "code": "discount_code_conflict", "detail": "taken"}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let draft = infra_payments::DiscountDraft {
        code: Some("SAVE5".to_owned()),
        amount: infra_payments::DiscountAmount::Flat {
            cents: 500,
            currency: "USD".to_owned(),
        },
        recur: false,
        recurring_intervals: Some(4),
        usage_limit: None,
        restrict_to: vec![],
        expires_at: None,
        note: None,
        ..founding_draft()
    };
    assert!(matches!(
        p.create_discount(&draft).await,
        Err(Error::Conflict(_))
    ));
}

#[tokio::test]
async fn find_queries_by_code_over_active_and_archived_and_skips_bad_codes() {
    let (p, server, _c) = paddle_with_server().await;
    Mock::given(method("GET"))
        .and(path("/discounts"))
        .and(query_param("code", "WELCOME20"))
        .and(query_param("status", "active,archived"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [], "meta": {}})))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(p.find_discount("WELCOME20").await.unwrap(), None);
    // Not a possible code: no request at all.
    assert_eq!(p.find_discount("WEL COME&x=1").await.unwrap(), None);
}

/// A transport error never carries the URL: discount codes typed by
/// buyers sit in the query string and must not reach logs or Sentry.
#[tokio::test]
async fn transport_errors_leave_the_url_out() {
    // A free local port nobody listens on (wiremock pools its servers).
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let p = support::paddle(
        &format!("http://127.0.0.1:{port}"),
        &infra_clock::FakeClock::at(T0),
    );
    match p.find_discount("SUMMER50").await {
        Err(Error::Backend(msg)) => {
            assert!(!msg.contains("SUMMER50"), "{msg}");
            assert!(!msg.contains("/discounts"), "{msg}");
        }
        other => panic!("expected a backend error, got {other:?}"),
    }
}

#[tokio::test]
async fn rate_limits_and_key_problems_are_retryable_backend_errors_bad_input_is_invalid() {
    for (status, backend) in [
        (429, true),
        (401, true),
        (403, true),
        (400, false),
        (409, false),
        (422, false),
    ] {
        let (p, server, _c) = paddle_with_server().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(json!({"error": {"type": "request_error", "code": "x"}})),
            )
            .mount(&server)
            .await;
        let res = p.get_subscription(&SubscriptionId::new("sub_1")).await;
        if backend {
            assert!(matches!(res, Err(Error::Backend(_))), "{status}: {res:?}");
        } else {
            assert!(matches!(res, Err(Error::Invalid(_))), "{status}: {res:?}");
        }
    }
}

#[tokio::test]
async fn provider_errors_are_backend_errors() {
    let (p, server, _c) = paddle_with_server().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    assert!(matches!(
        p.get_subscription(&SubscriptionId::new("sub_1")).await,
        Err(Error::Backend(_))
    ));
}

#[test]
fn rfc3339_helpers_round_trip_and_refuse_impossible_dates() {
    use infra_payments::paddle::{format_rfc3339, parse_rfc3339_ms};
    assert_eq!(format_rfc3339(1_801_353_600), "2027-01-31T00:00:00Z");
    assert_eq!(
        parse_rfc3339_ms("2027-01-31T00:00:00.123456Z"),
        Some(1_801_353_600_123)
    );
    assert_eq!(
        parse_rfc3339_ms("2027-01-31T02:00:00+02:00"),
        Some(1_801_353_600_000)
    );
    assert_eq!(parse_rfc3339_ms("2027-02-31T00:00:00Z"), None);
    assert_eq!(parse_rfc3339_ms("not a date"), None);
}
