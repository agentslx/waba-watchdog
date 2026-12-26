//! Seam 3: behavior every `PaymentProvider` impl must have. Run against the
//! in-memory fake now; ticket 10 runs the same cases against Paddle (wiremock),
//! with its own way to sign a webhook body.

use infra_payments::{
    BillingCycle, CheckoutRequest, CustomerId, Error, MemoryPayments, PaymentProvider,
    Subscription, SubscriptionId, SubscriptionStatus, WebhookEvent, WebhookEventType,
    WebhookRequest,
};

fn checkout_request() -> CheckoutRequest {
    CheckoutRequest {
        workspace_id: "ws_1".to_owned(),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        quantity: 1,
        customer_email: "ann@acme.example".to_owned(),
        customer_id: None,
        discount_code: None,
        locale: "vi".to_owned(),
        return_url: "https://app.example/vi/plan/".to_owned(),
    }
}

fn subscription() -> Subscription {
    Subscription {
        id: SubscriptionId::new("sub_1"),
        customer_id: CustomerId::new("ctm_1"),
        workspace_id: Some("ws_1".to_owned()),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Monthly,
        status: SubscriptionStatus::Active,
        quantity: 1,
        current_period_ends_at: Some(1_769_904_000),
        cancel_at_period_end: false,
    }
}

fn event() -> WebhookEvent {
    WebhookEvent {
        id: "evt_1".to_owned(),
        event_type: WebhookEventType::SubscriptionCreated,
        occurred_at: 1_767_225_600,
        subscription: Some(subscription()),
    }
}

#[tokio::test]
async fn checkout_returns_an_id_and_a_url() {
    let p = MemoryPayments::new();
    let c = p.create_checkout(&checkout_request()).await.unwrap();
    assert!(!c.id.is_empty());
    assert!(c.url.starts_with("https://"));
}

#[tokio::test]
async fn checkout_needs_at_least_one_unit() {
    let p = MemoryPayments::new();
    let req = CheckoutRequest {
        quantity: 0,
        ..checkout_request()
    };
    assert!(matches!(
        p.create_checkout(&req).await,
        Err(Error::Invalid(_))
    ));
}

#[tokio::test]
async fn portal_session_for_known_customer() {
    let p = MemoryPayments::new();
    p.put_subscription(subscription());
    let s = p.customer_portal(&CustomerId::new("ctm_1")).await.unwrap();
    assert!(s.url.starts_with("https://"));
    assert!(matches!(
        p.customer_portal(&CustomerId::new("ctm_unknown")).await,
        Err(Error::NotFound)
    ));
}

#[tokio::test]
async fn subscription_read_back_or_none() {
    let p = MemoryPayments::new();
    p.put_subscription(subscription());
    assert_eq!(
        p.get_subscription(&SubscriptionId::new("sub_1"))
            .await
            .unwrap(),
        Some(subscription())
    );
    assert_eq!(
        p.get_subscription(&SubscriptionId::new("sub_x"))
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn signed_webhook_verifies_to_its_event() {
    let p = MemoryPayments::new();
    let req = p.signed_webhook(&event());
    assert_eq!(p.verify_webhook(&req).unwrap(), event());
}

#[tokio::test]
async fn tampered_or_unsigned_webhook_is_rejected() {
    let p = MemoryPayments::new();
    let mut req = p.signed_webhook(&event());
    req.body = req.body.replace("evt_1", "evt_2");
    assert!(matches!(
        p.verify_webhook(&req),
        Err(Error::InvalidSignature)
    ));
    let unsigned = WebhookRequest {
        signature: None,
        body: serde_json::to_string(&event()).unwrap(),
    };
    assert!(matches!(
        p.verify_webhook(&unsigned),
        Err(Error::InvalidSignature)
    ));
}

#[tokio::test]
async fn fake_records_checkouts_for_assertions() {
    let p = MemoryPayments::new();
    p.create_checkout(&checkout_request()).await.unwrap();
    assert_eq!(p.checkouts(), vec![checkout_request()]);
}
