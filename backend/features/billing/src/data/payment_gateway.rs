//! `PaymentGateway` over `infra-payments` (Paddle in AWS, the in-memory fake
//! locally). Maps provider types to domain types.

use std::sync::Arc;

use async_trait::async_trait;
use infra_payments::{
    BillingCycle, CheckoutCustomer, CheckoutRequest, CustomerId, Error, PaymentProvider,
    Subscription, SubscriptionChange, SubscriptionId, WebhookEventType, WebhookRequest,
};
use shared_entities::entitlements::PlanId;

use crate::domain::entities::subscription::{Cycle, PaidSubscription, SubscriptionStatus};
use crate::domain::repositories::{
    CheckoutLine, CheckoutOrder, CheckoutSession, Payer, PaymentError, PaymentEvent,
    PaymentGateway, SubscriptionEvent,
};

pub struct ProviderGateway {
    provider: Arc<dyn PaymentProvider>,
}

impl ProviderGateway {
    pub fn new(provider: Arc<dyn PaymentProvider>) -> Self {
        Self { provider }
    }
}

fn error(e: Error) -> PaymentError {
    match e {
        Error::Invalid(m) => PaymentError::Invalid(m),
        Error::NotFound => PaymentError::NotFound,
        Error::InvalidSignature => PaymentError::InvalidSignature,
        Error::Malformed(m) => PaymentError::Malformed(m),
        Error::Backend(m) => PaymentError::Unavailable(m),
    }
}

fn cycle(c: Cycle) -> BillingCycle {
    match c {
        Cycle::Monthly => BillingCycle::Monthly,
        Cycle::Annual => BillingCycle::Annual,
    }
}

fn subscription(s: Subscription, event_at_ms: i64) -> Result<PaidSubscription, PaymentError> {
    use infra_payments::SubscriptionStatus as S;
    Ok(PaidSubscription {
        plan: PlanId::parse(&s.plan)
            .ok_or_else(|| PaymentError::Malformed(format!("unknown plan {}", s.plan)))?,
        id: s.id.as_str().to_owned(),
        customer_id: s.customer_id.as_str().to_owned(),
        cycle: match s.cycle {
            BillingCycle::Monthly => Cycle::Monthly,
            BillingCycle::Annual => Cycle::Annual,
        },
        status: match s.status {
            S::Trialing => SubscriptionStatus::Trialing,
            S::Active => SubscriptionStatus::Active,
            S::PastDue => SubscriptionStatus::PastDue,
            S::Paused => SubscriptionStatus::Paused,
            S::Canceled => SubscriptionStatus::Canceled,
        },
        wabas: s.quantity,
        current_period_ends_at: s.current_period_ends_at,
        cancel_at_period_end: s.cancel_at_period_end,
        event_at_ms,
    })
}

fn kind(t: &WebhookEventType) -> String {
    match t {
        WebhookEventType::Other(o) => o.clone(),
        known => serde_json::to_value(known)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
    }
}

#[async_trait]
impl PaymentGateway for ProviderGateway {
    fn checkout(&self, order: &CheckoutOrder) -> Result<CheckoutSession, PaymentError> {
        let c = self
            .provider
            .create_checkout(&CheckoutRequest {
                workspace_id: order.workspace_id.clone(),
                plan: order.plan.as_str().to_owned(),
                cycle: cycle(order.cycle),
                quantity: order.wabas,
                customer_email: order.email.clone(),
                customer_id: order.customer_id.clone().map(CustomerId::new),
                discount_code: order.discount_code.clone(),
                locale: order.locale.clone(),
                return_url: order.success_url.clone(),
            })
            .map_err(error)?;
        Ok(CheckoutSession {
            items: c
                .items
                .into_iter()
                .map(|i| CheckoutLine {
                    price_id: i.price_id,
                    quantity: i.quantity,
                })
                .collect(),
            workspace_id: c.workspace_id,
            payer: match c.customer {
                CheckoutCustomer::Id(id) => Payer::CustomerId(id.as_str().to_owned()),
                CheckoutCustomer::Email(e) => Payer::Email(e),
            },
            discount_code: c.discount_code,
            locale: c.locale,
            success_url: c.success_url,
        })
    }

    async fn change(
        &self,
        subscription_id: &str,
        plan: PlanId,
        c: Cycle,
        wabas: u32,
        now_ms: i64,
    ) -> Result<PaidSubscription, PaymentError> {
        let s = self
            .provider
            .change_subscription(
                &SubscriptionId::new(subscription_id),
                &SubscriptionChange {
                    plan: plan.as_str().to_owned(),
                    cycle: cycle(c),
                    quantity: wabas,
                },
            )
            .await
            .map_err(error)?;
        subscription(s, now_ms)
    }

    async fn portal_url(&self, customer_id: &str) -> Result<String, PaymentError> {
        self.provider
            .customer_portal(&CustomerId::new(customer_id))
            .await
            .map(|p| p.url)
            .map_err(error)
    }

    fn verify_webhook(
        &self,
        signature: Option<&str>,
        body: &str,
    ) -> Result<PaymentEvent, PaymentError> {
        let e = self
            .provider
            .verify_webhook(&WebhookRequest {
                signature: signature.map(str::to_owned),
                body: body.to_owned(),
            })
            .map_err(error)?;
        let subscription = match e.subscription {
            Some(s) => Some(SubscriptionEvent {
                workspace_id: s.workspace_id.clone(),
                subscription: subscription(s, e.occurred_at_ms)?,
            }),
            None => None,
        };
        Ok(PaymentEvent {
            kind: kind(&e.event_type),
            id: e.id,
            subscription,
        })
    }
}
