//! Seam 3: behavior every `PaymentProvider` impl must have. Each case runs
//! against the in-memory fake and against Paddle (wiremock for the API,
//! Paddle-signed webhook bodies).

mod support;

use async_trait::async_trait;
use infra_clock::FakeClock;
use infra_payments::{
    BillingCycle, CheckoutCustomer, CheckoutRequest, CustomerId, Error, MemoryPayments,
    PaymentProvider, Subscription, SubscriptionChange, SubscriptionId, SubscriptionStatus,
    WebhookEvent, WebhookEventType, WebhookRequest,
};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// How a test puts state into an impl and signs a webhook for it.
#[async_trait]
trait Harness {
    fn provider(&self) -> &dyn PaymentProvider;
    /// The provider knows `s` (and its customer).
    async fn knows(&self, s: &Subscription);
    /// A change of `s.id` answers with `s`.
    async fn changes_to(&self, s: &Subscription);
    fn signed(&self, e: &WebhookEvent) -> WebhookRequest;
}

struct Memory(MemoryPayments);

#[async_trait]
impl Harness for Memory {
    fn provider(&self) -> &dyn PaymentProvider {
        &self.0
    }
    async fn knows(&self, s: &Subscription) {
        self.0.put_subscription(s.clone());
    }
    async fn changes_to(&self, _s: &Subscription) {}
    fn signed(&self, e: &WebhookEvent) -> WebhookRequest {
        self.0.signed_webhook(e)
    }
}

struct PaddleHarness {
    paddle: infra_payments::paddle::Paddle,
    server: MockServer,
    clock: FakeClock,
}

#[async_trait]
impl Harness for PaddleHarness {
    fn provider(&self) -> &dyn PaymentProvider {
        &self.paddle
    }
    async fn knows(&self, s: &Subscription) {
        Mock::given(method("GET"))
            .and(path(format!("/subscriptions/{}", s.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"data": support::subscription_json(s), "meta": {"request_id": "r1"}}),
            ))
            .mount(&self.server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/customers/{}/portal-sessions", s.customer_id)))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "data": {
                    "id": "cpls_01fake",
                    "customer_id": s.customer_id.as_str(),
                    "urls": {
                        "general": {"overview": format!("https://sandbox-customer-portal.paddle.com/cpl_fake?action=overview&token={}", "pga_fake")},
                        "subscriptions": []
                    },
                    "created_at": support::rfc3339_ms(support::T0 * 1000)
                },
                "meta": {"request_id": "r2"}
            })))
            .mount(&self.server)
            .await;
    }
    async fn changes_to(&self, s: &Subscription) {
        Mock::given(method("PATCH"))
            .and(path(format!("/subscriptions/{}", s.id)))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"data": support::subscription_json(s), "meta": {}})),
            )
            .mount(&self.server)
            .await;
    }
    fn signed(&self, e: &WebhookEvent) -> WebhookRequest {
        support::signed(e, &self.clock)
    }
}

async fn harnesses() -> Vec<(&'static str, Box<dyn Harness>)> {
    let (paddle, server, clock) = support::paddle_with_server().await;
    vec![
        ("memory", Box::new(Memory(MemoryPayments::new()))),
        (
            "paddle",
            Box::new(PaddleHarness {
                paddle,
                server,
                clock,
            }),
        ),
    ]
}

fn checkout_request() -> CheckoutRequest {
    CheckoutRequest {
        workspace_id: "ws_1".to_owned(),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        quantity: 1,
        customer_email: "ann@acme.example".to_owned(),
        customer_id: None,
        discount_code: None,
        locale: "pt-BR".to_owned(),
        return_url: "https://app.example/pt-BR/plan/?checkout=success".to_owned(),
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
        current_period_ends_at: Some(1_801_440_000),
        cancel_at_period_end: false,
    }
}

fn event() -> WebhookEvent {
    WebhookEvent {
        id: "evt_1".to_owned(),
        event_type: WebhookEventType::SubscriptionCreated,
        occurred_at_ms: support::T0 * 1000 + 250,
        subscription: Some(subscription()),
    }
}

#[tokio::test]
async fn checkout_prices_the_plan_and_carries_the_workspace() {
    for (name, h) in harnesses().await {
        let c = h.provider().create_checkout(&checkout_request()).unwrap();
        assert_eq!(c.items.len(), 1, "{name}");
        assert_eq!(c.items[0].quantity, 1, "{name}");
        assert!(!c.items[0].price_id.is_empty(), "{name}");
        assert_eq!(c.workspace_id, "ws_1", "{name}");
        assert_eq!(
            c.customer,
            CheckoutCustomer::Email("ann@acme.example".to_owned()),
            "{name}"
        );
        assert_eq!(c.success_url, checkout_request().return_url, "{name}");
        let monthly = h
            .provider()
            .create_checkout(&CheckoutRequest {
                cycle: BillingCycle::Monthly,
                ..checkout_request()
            })
            .unwrap();
        assert_ne!(monthly.items[0].price_id, c.items[0].price_id, "{name}");
    }
}

#[tokio::test]
async fn checkout_reuses_a_known_customer() {
    for (name, h) in harnesses().await {
        let req = CheckoutRequest {
            customer_id: Some(CustomerId::new("ctm_1")),
            ..checkout_request()
        };
        let c = h.provider().create_checkout(&req).unwrap();
        assert_eq!(
            c.customer,
            CheckoutCustomer::Id(CustomerId::new("ctm_1")),
            "{name}"
        );
    }
}

#[tokio::test]
async fn checkout_refuses_plans_that_are_not_self_serve_and_bad_quantities() {
    for (name, h) in harnesses().await {
        for plan in ["free", "scale", "enterprise", "gold"] {
            let req = CheckoutRequest {
                plan: plan.to_owned(),
                ..checkout_request()
            };
            assert!(
                matches!(h.provider().create_checkout(&req), Err(Error::Invalid(_))),
                "{name} {plan}"
            );
        }
        let req = CheckoutRequest {
            quantity: 0,
            ..checkout_request()
        };
        assert!(
            matches!(h.provider().create_checkout(&req), Err(Error::Invalid(_))),
            "{name}"
        );
    }
}

#[tokio::test]
async fn portal_session_for_known_customer() {
    for (name, h) in harnesses().await {
        h.knows(&subscription()).await;
        let s = h
            .provider()
            .customer_portal(&CustomerId::new("ctm_1"))
            .await
            .unwrap();
        assert!(s.url.starts_with("https://"), "{name}");
        assert!(
            matches!(
                h.provider()
                    .customer_portal(&CustomerId::new("ctm_unknown"))
                    .await,
                Err(Error::NotFound)
            ),
            "{name}"
        );
    }
}

#[tokio::test]
async fn subscription_read_back_or_none() {
    for (name, h) in harnesses().await {
        h.knows(&subscription()).await;
        assert_eq!(
            h.provider()
                .get_subscription(&SubscriptionId::new("sub_1"))
                .await
                .unwrap(),
            Some(subscription()),
            "{name}"
        );
        assert_eq!(
            h.provider()
                .get_subscription(&SubscriptionId::new("sub_x"))
                .await
                .unwrap(),
            None,
            "{name}"
        );
    }
}

#[tokio::test]
async fn change_moves_a_subscription_to_another_plan() {
    for (name, h) in harnesses().await {
        h.knows(&subscription()).await;
        let after = Subscription {
            plan: "agency".to_owned(),
            cycle: BillingCycle::Annual,
            quantity: 12,
            ..subscription()
        };
        h.changes_to(&after).await;
        let change = SubscriptionChange {
            plan: "agency".to_owned(),
            cycle: BillingCycle::Annual,
            quantity: 12,
        };
        let got = h
            .provider()
            .change_subscription(&SubscriptionId::new("sub_1"), &change)
            .await
            .unwrap();
        assert_eq!(got, after, "{name}");
        assert!(
            matches!(
                h.provider()
                    .change_subscription(&SubscriptionId::new("sub_x"), &change)
                    .await,
                Err(Error::NotFound)
            ),
            "{name}"
        );
    }
}

#[tokio::test]
async fn signed_webhook_verifies_to_its_event() {
    for (name, h) in harnesses().await {
        let req = h.signed(&event());
        assert_eq!(
            h.provider().verify_webhook(&req).unwrap(),
            event(),
            "{name}"
        );
    }
}

#[tokio::test]
async fn transaction_webhook_has_no_subscription() {
    for (name, h) in harnesses().await {
        let e = WebhookEvent {
            event_type: WebhookEventType::TransactionPaymentFailed,
            subscription: None,
            ..event()
        };
        assert_eq!(
            h.provider().verify_webhook(&h.signed(&e)).unwrap(),
            e,
            "{name}"
        );
    }
}

#[tokio::test]
async fn tampered_or_unsigned_webhook_is_rejected() {
    for (name, h) in harnesses().await {
        let mut req = h.signed(&event());
        req.body = req.body.replace("evt_1", "evt_2");
        assert!(
            matches!(
                h.provider().verify_webhook(&req),
                Err(Error::InvalidSignature)
            ),
            "{name}"
        );
        let unsigned = WebhookRequest {
            signature: None,
            ..h.signed(&event())
        };
        assert!(
            matches!(
                h.provider().verify_webhook(&unsigned),
                Err(Error::InvalidSignature)
            ),
            "{name}"
        );
    }
}

#[tokio::test]
async fn fake_records_checkouts_for_assertions() {
    let p = MemoryPayments::new();
    p.create_checkout(&checkout_request()).unwrap();
    assert_eq!(p.checkouts(), vec![checkout_request()]);
}
