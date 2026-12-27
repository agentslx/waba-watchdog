//! `PaymentGateway` over `infra-payments` (Paddle in AWS, the in-memory fake
//! locally). Maps provider types to domain types.

use std::sync::Arc;

use async_trait::async_trait;
use infra_payments::{
    BillingCycle, CheckoutCustomer, CheckoutRequest, CustomerId, DiscountAmount, DiscountDraft,
    DiscountId, DiscountStatus, Error, PaymentProvider, PlanPrice, Subscription,
    SubscriptionChange, SubscriptionId, WebhookEventType, WebhookRequest,
};
use shared_entities::entitlements::PlanId;

use crate::domain::entities::regional_band::Band;
use crate::domain::entities::discount::{Discount, DiscountTerms, DiscountValue, PlanCycle};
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
        Error::Conflict(m) => PaymentError::Conflict(m),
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

fn draft(t: &DiscountTerms) -> Result<DiscountDraft, PaymentError> {
    let restrict_to = t
        .plans
        .iter()
        .map(|p| {
            PlanPrice::new(p.plan.as_str(), cycle(p.cycle)).ok_or_else(|| {
                PaymentError::Invalid(format!("plan {} is not self-serve", p.plan.as_str()))
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(DiscountDraft {
        code: t.code.clone(),
        description: t.description.clone(),
        amount: match &t.value {
            DiscountValue::Percent(p) => DiscountAmount::Percent(*p),
            DiscountValue::Flat { cents, currency } => DiscountAmount::Flat {
                cents: *cents,
                currency: currency.clone(),
            },
        },
        recur: t.recur,
        recurring_intervals: t.recurring_intervals,
        usage_limit: t.usage_limit,
        restrict_to,
        expires_at: t.expires_at,
        note: t.regions_note.clone(),
    })
}

fn discount(d: infra_payments::Discount) -> Discount {
    Discount {
        id: d.id.as_str().to_owned(),
        terms: DiscountTerms {
            code: d.code,
            description: d.description,
            value: match d.amount {
                DiscountAmount::Percent(p) => DiscountValue::Percent(p),
                DiscountAmount::Flat { cents, currency } => DiscountValue::Flat { cents, currency },
            },
            plans: d
                .restrict_to
                .iter()
                .filter_map(|p| {
                    Some(PlanCycle {
                        plan: PlanId::parse(p.plan)?,
                        cycle: match p.cycle {
                            BillingCycle::Monthly => Cycle::Monthly,
                            BillingCycle::Annual => Cycle::Annual,
                        },
                    })
                })
                .collect(),
            expires_at: d.expires_at,
            usage_limit: d.usage_limit,
            recur: d.recur,
            recurring_intervals: d.recurring_intervals,
            regions_note: d.note,
        },
        archived: d.status == DiscountStatus::Archived,
        times_used: d.times_used,
        created_at: d.created_at,
        updated_at: d.updated_at,
    }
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
    fn offers(&self, plan: PlanId, c: Cycle, band: Band) -> bool {
        self.provider
            .offers(plan.as_str(), cycle(c), band.price_band())
    }

    fn checkout(&self, order: &CheckoutOrder) -> Result<CheckoutSession, PaymentError> {
        let c = self
            .provider
            .create_checkout(&CheckoutRequest {
                workspace_id: order.workspace_id.clone(),
                workspace_token: order.workspace_token.clone(),
                plan: order.plan.as_str().to_owned(),
                cycle: cycle(order.cycle),
                quantity: order.wabas,
                price_band: order.band.price_band().map(str::to_owned),
                customer_email: order.email.clone(),
                customer_id: order.customer_id.clone().map(CustomerId::new),
                discount_code: order.discount_code.clone(),
                discount_id: order.discount_id.clone().map(DiscountId::new),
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
            workspace_token: c.workspace_token,
            payer: match c.customer {
                CheckoutCustomer::Id(id) => Payer::CustomerId(id.as_str().to_owned()),
                CheckoutCustomer::Email(e) => Payer::Email(e),
            },
            discount_code: c.discount_code,
            discount_id: c.discount_id.map(|d| d.as_str().to_owned()),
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
        band: Band,
        stamp_ms: i64,
    ) -> Result<PaidSubscription, PaymentError> {
        let s = self
            .provider
            .change_subscription(
                &SubscriptionId::new(subscription_id),
                &SubscriptionChange {
                    plan: plan.as_str().to_owned(),
                    cycle: cycle(c),
                    quantity: wabas,
                    price_band: band.price_band().map(str::to_owned),
                },
            )
            .await
            .map_err(error)?;
        subscription(s, stamp_ms)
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
                workspace_token: s.workspace_token.clone(),
                discount_id: s.discount_id.as_ref().map(|d| d.as_str().to_owned()),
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

    async fn create_discount(&self, terms: &DiscountTerms) -> Result<Discount, PaymentError> {
        let d = self
            .provider
            .create_discount(&draft(terms)?)
            .await
            .map_err(error)?;
        Ok(discount(d))
    }

    async fn update_discount(
        &self,
        id: &str,
        terms: &DiscountTerms,
    ) -> Result<Discount, PaymentError> {
        let d = self
            .provider
            .update_discount(&DiscountId::new(id), &draft(terms)?)
            .await
            .map_err(error)?;
        Ok(discount(d))
    }

    async fn archive_discount(&self, id: &str) -> Result<Discount, PaymentError> {
        self.provider
            .archive_discount(&DiscountId::new(id))
            .await
            .map(discount)
            .map_err(error)
    }

    async fn get_discount(&self, id: &str) -> Result<Option<Discount>, PaymentError> {
        self.provider
            .get_discount(&DiscountId::new(id))
            .await
            .map(|d| d.map(discount))
            .map_err(error)
    }

    async fn find_discount(&self, code: &str) -> Result<Option<Discount>, PaymentError> {
        self.provider
            .find_discount(code)
            .await
            .map(|d| d.map(discount))
            .map_err(error)
    }
}
