//! Seam 3: behavior every `PaymentProvider` impl must have. Each case runs
//! against the in-memory fake and against Paddle (wiremock for the API,
//! Paddle-signed webhook bodies).

mod support;

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::FakeClock;
use infra_payments::{
    BillingCycle, CheckoutCustomer, CheckoutRequest, CustomerId, Discount, DiscountAmount,
    DiscountDraft, DiscountId, DiscountStatus, Error, MemoryPayments, PaymentProvider, PlanPrice,
    Subscription, SubscriptionChange, SubscriptionId, SubscriptionStatus, WebhookEvent,
    WebhookEventType, WebhookRequest,
};
use serde_json::json;
use wiremock::matchers::{body_json, method, path, query_param};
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
    /// A create of `d.code` answers with `d` once; a second one conflicts.
    /// Reads of `d` by id and code answer with `d`.
    async fn will_create(&self, d: &Discount);
    /// An update (or archive) of `d.id` answers with `d`.
    async fn will_update(&self, d: &Discount);
    async fn will_archive(&self, d: &Discount);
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
    async fn will_create(&self, _d: &Discount) {}
    async fn will_update(&self, _d: &Discount) {}
    async fn will_archive(&self, _d: &Discount) {}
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
    async fn will_create(&self, d: &Discount) {
        let body = json!({"data": support::discount_json(d), "meta": {"request_id": "r3"}});
        Mock::given(method("POST"))
            .and(path("/discounts"))
            .respond_with(ResponseTemplate::new(201).set_body_json(body.clone()))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&self.server)
            .await;
        Mock::given(method("POST"))
            .and(path("/discounts"))
            .respond_with(
                ResponseTemplate::new(409)
                    .set_body_json(support::paddle_error("discount_code_conflict")),
            )
            .mount(&self.server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/discounts/{}", d.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(body.clone()))
            .mount(&self.server)
            .await;
        if let Some(code) = &d.code {
            Mock::given(method("GET"))
                .and(path("/discounts"))
                .and(query_param("code", code.as_str()))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "data": [support::discount_json(d)],
                    "meta": {"request_id": "r4", "pagination": {"per_page": 50, "next": "https://sandbox-api.paddle.com/discounts?after=x", "has_more": false, "estimated_total": 1}}
                })))
                .with_priority(1)
                .mount(&self.server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/discounts"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [],
                "meta": {"request_id": "r5", "pagination": {"per_page": 50, "next": "https://sandbox-api.paddle.com/discounts?after=x", "has_more": false, "estimated_total": 0}}
            })))
            .with_priority(10)
            .mount(&self.server)
            .await;
    }
    async fn will_update(&self, d: &Discount) {
        Mock::given(method("PATCH"))
            .and(path(format!("/discounts/{}", d.id)))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"data": support::discount_json(d), "meta": {}})),
            )
            .mount(&self.server)
            .await;
    }
    async fn will_archive(&self, d: &Discount) {
        Mock::given(method("PATCH"))
            .and(path(format!("/discounts/{}", d.id)))
            .and(body_json(json!({"status": "archived"})))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"data": support::discount_json(d), "meta": {}})),
            )
            .with_priority(1)
            .mount(&self.server)
            .await;
    }
}

async fn harnesses() -> Vec<(&'static str, Box<dyn Harness>)> {
    let (paddle, server, clock) = support::paddle_with_server().await;
    vec![
        (
            "memory",
            Box::new(Memory(MemoryPayments::with_clock(Arc::new(FakeClock::at(
                support::T0,
            ))))),
        ),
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
        workspace_token: "tok_ws_1".to_owned(),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        quantity: 1,
        price_band: None,
        customer_email: "ann@acme.example".to_owned(),
        customer_id: None,
        discount_code: None,
        discount_id: None,
        locale: "pt-BR".to_owned(),
        return_url: "https://app.example/pt-BR/plan/?checkout=success".to_owned(),
    }
}

fn subscription() -> Subscription {
    Subscription {
        id: SubscriptionId::new("sub_1"),
        customer_id: CustomerId::new("ctm_1"),
        workspace_id: Some("ws_1".to_owned()),
        workspace_token: Some("tok_ws_1".to_owned()),
        plan: "pro".to_owned(),
        cycle: BillingCycle::Monthly,
        status: SubscriptionStatus::Active,
        quantity: 1,
        current_period_ends_at: Some(1_801_440_000),
        cancel_at_period_end: false,
        discount_id: None,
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
        assert_eq!(c.workspace_token, "tok_ws_1", "{name}");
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
            price_band: None,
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

fn draft() -> DiscountDraft {
    DiscountDraft {
        code: Some("WELCOME20".to_owned()),
        description: "Launch offer".to_owned(),
        amount: DiscountAmount::Percent(20),
        recur: true,
        recurring_intervals: Some(3),
        usage_limit: Some(50),
        restrict_to: vec![
            PlanPrice::new("pro", BillingCycle::Annual).unwrap(),
            PlanPrice::new("agency", BillingCycle::Annual).unwrap(),
        ],
        expires_at: Some(support::T0 + 30 * 86_400),
        note: Some("LATAM launch".to_owned()),
    }
}

/// `d` as the provider holds it right after creating it with id `id`.
fn held(id: &DiscountId, d: &DiscountDraft) -> Discount {
    Discount {
        id: id.clone(),
        status: DiscountStatus::Active,
        code: d.code.clone(),
        description: d.description.clone(),
        amount: d.amount.clone(),
        recur: d.recur,
        recurring_intervals: d.recurring_intervals,
        usage_limit: d.usage_limit,
        restrict_to: d.restrict_to.clone(),
        expires_at: d.expires_at,
        note: d.note.clone(),
        times_used: 0,
        created_at: support::T0,
        updated_at: support::T0,
    }
}

const PADDLE_DISCOUNT: &str = "dsc_01jfakediscountwelcome2000";

#[tokio::test]
async fn a_created_discount_reads_back_by_id_and_code() {
    for (name, h) in harnesses().await {
        h.will_create(&held(&DiscountId::new(PADDLE_DISCOUNT), &draft()))
            .await;
        let created = h.provider().create_discount(&draft()).await.unwrap();
        assert!(!created.id.as_str().is_empty(), "{name}");
        assert_eq!(created, held(&created.id, &draft()), "{name}");
        assert_eq!(
            h.provider().get_discount(&created.id).await.unwrap(),
            Some(created.clone()),
            "{name}"
        );
        assert_eq!(
            h.provider().find_discount("WELCOME20").await.unwrap(),
            Some(created),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_taken_code_conflicts() {
    for (name, h) in harnesses().await {
        h.will_create(&held(&DiscountId::new(PADDLE_DISCOUNT), &draft()))
            .await;
        h.provider().create_discount(&draft()).await.unwrap();
        assert!(
            matches!(
                h.provider().create_discount(&draft()).await,
                Err(Error::Conflict(_))
            ),
            "{name}"
        );
    }
}

#[tokio::test]
async fn unknown_discounts_are_none_or_not_found() {
    for (name, h) in harnesses().await {
        h.will_create(&held(&DiscountId::new(PADDLE_DISCOUNT), &draft()))
            .await;
        let unknown = DiscountId::new("dsc_01jfakeunknown000000000000");
        assert_eq!(
            h.provider().get_discount(&unknown).await.unwrap(),
            None,
            "{name}"
        );
        assert_eq!(
            h.provider().find_discount("NOPE").await.unwrap(),
            None,
            "{name}"
        );
        assert!(
            matches!(
                h.provider().update_discount(&unknown, &draft()).await,
                Err(Error::NotFound)
            ),
            "{name}"
        );
        assert!(
            matches!(
                h.provider().archive_discount(&unknown).await,
                Err(Error::NotFound)
            ),
            "{name}"
        );
    }
}

#[tokio::test]
async fn update_replaces_the_fields_and_archive_makes_it_unusable() {
    for (name, h) in harnesses().await {
        h.will_create(&held(&DiscountId::new(PADDLE_DISCOUNT), &draft()))
            .await;
        let created = h.provider().create_discount(&draft()).await.unwrap();
        let edited = DiscountDraft {
            code: Some("WELCOME5".to_owned()),
            amount: DiscountAmount::Flat {
                cents: 500,
                currency: "USD".to_owned(),
            },
            recur: false,
            recurring_intervals: None,
            usage_limit: None,
            restrict_to: vec![],
            expires_at: None,
            note: None,
            ..draft()
        };
        let after = held(&created.id, &edited);
        h.will_update(&after).await;
        assert_eq!(
            h.provider()
                .update_discount(&created.id, &edited)
                .await
                .unwrap(),
            after,
            "{name}"
        );
        let archived = Discount {
            status: DiscountStatus::Archived,
            ..after.clone()
        };
        h.will_archive(&archived).await;
        assert_eq!(
            h.provider().archive_discount(&created.id).await.unwrap(),
            archived,
            "{name}"
        );
    }
}

#[tokio::test]
async fn checkout_carries_a_discount_by_code_or_id() {
    for (name, h) in harnesses().await {
        let by_code = CheckoutRequest {
            discount_code: Some("WELCOME20".to_owned()),
            ..checkout_request()
        };
        let c = h.provider().create_checkout(&by_code).unwrap();
        assert_eq!(c.discount_code.as_deref(), Some("WELCOME20"), "{name}");
        assert_eq!(c.discount_id, None, "{name}");
        let by_id = CheckoutRequest {
            discount_id: Some(DiscountId::new("dsc_founding")),
            ..checkout_request()
        };
        let c = h.provider().create_checkout(&by_id).unwrap();
        assert_eq!(
            c.discount_id,
            Some(DiscountId::new("dsc_founding")),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_subscription_webhook_carries_its_discount() {
    for (name, h) in harnesses().await {
        let e = WebhookEvent {
            subscription: Some(Subscription {
                cycle: BillingCycle::Annual,
                discount_id: Some(DiscountId::new("dsc_01jfakefounding00000000000")),
                ..subscription()
            }),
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
async fn fake_finds_codes_case_insensitively_and_counts_uses() {
    let p = MemoryPayments::with_clock(Arc::new(FakeClock::at(support::T0)));
    let d = p.create_discount(&draft()).await.unwrap();
    assert_eq!(
        p.find_discount("welcome20").await.unwrap().unwrap().id,
        d.id
    );
    p.redeem_discount(&d.id);
    assert_eq!(p.get_discount(&d.id).await.unwrap().unwrap().times_used, 1);
}

#[tokio::test]
async fn fake_records_checkouts_for_assertions() {
    let p = MemoryPayments::new();
    p.create_checkout(&checkout_request()).unwrap();
    assert_eq!(p.checkouts(), vec![checkout_request()]);
}

#[tokio::test]
async fn a_price_band_has_its_own_price_ids_and_an_unknown_band_is_refused() {
    for (name, h) in harnesses().await {
        let p = h.provider();
        assert!(p.offers("pro", BillingCycle::Monthly, None), "{name}");
        assert!(
            p.offers("pro", BillingCycle::Monthly, Some(support::BAND)),
            "{name}"
        );
        assert!(!p.offers("free", BillingCycle::Monthly, None), "{name}");
        let list = p.create_checkout(&checkout_request()).unwrap();
        let banded = p
            .create_checkout(&CheckoutRequest {
                price_band: Some(support::BAND.to_owned()),
                ..checkout_request()
            })
            .unwrap();
        assert_ne!(list.items[0].price_id, banded.items[0].price_id, "{name}");
    }
    // Paddle knows only the bands in its price book.
    let (paddle, _s, _c) = support::paddle_with_server().await;
    assert!(!paddle.offers("pro", BillingCycle::Monthly, Some("zz")));
}

#[tokio::test]
async fn fake_limits_bands_and_records_changes() {
    let p = MemoryPayments::new();
    assert!(p.offers("pro", BillingCycle::Annual, Some("zz")));
    p.set_price_bands(&["b"]);
    assert!(p.offers("pro", BillingCycle::Annual, Some("b")));
    assert!(!p.offers("pro", BillingCycle::Annual, Some("c")));
    let req = CheckoutRequest {
        price_band: Some("c".to_owned()),
        ..checkout_request()
    };
    assert!(matches!(p.create_checkout(&req), Err(Error::Invalid(_))));
    p.put_subscription(subscription());
    let change = SubscriptionChange {
        plan: "pro".to_owned(),
        cycle: BillingCycle::Annual,
        quantity: 1,
        price_band: Some("b".to_owned()),
    };
    p.change_subscription(&SubscriptionId::new("sub_1"), &change)
        .await
        .unwrap();
    assert_eq!(p.changes(), vec![(SubscriptionId::new("sub_1"), change)]);
}
