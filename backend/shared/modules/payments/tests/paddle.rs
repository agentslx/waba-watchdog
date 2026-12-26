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
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, ResponseTemplate};

fn request(plan: &str, cycle: BillingCycle, quantity: u32) -> CheckoutRequest {
    CheckoutRequest {
        workspace_id: "ws_1".to_owned(),
        plan: plan.to_owned(),
        cycle,
        quantity,
        customer_email: "ann@acme.example".to_owned(),
        customer_id: None,
        discount_code: None,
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
        plan: "agency".to_owned(),
        cycle: BillingCycle::Monthly,
        status: infra_payments::SubscriptionStatus::Active,
        quantity: 11,
        current_period_ends_at: None,
        cancel_at_period_end: false,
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
            },
        )
        .await
        .unwrap();
    assert_eq!(got, sub);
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
