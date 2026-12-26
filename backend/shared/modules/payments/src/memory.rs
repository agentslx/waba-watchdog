//! In-memory fake provider. Price ids are `pri_fake_<plan>_<cycle>` (one
//! item, quantity as requested). Webhook bodies are the JSON of
//! [`WebhookEvent`], signed with a fake keyed hash (not cryptographic: tests
//! only).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::{
    Checkout, CheckoutCustomer, CheckoutItem, CheckoutRequest, CustomerId, Error, PaymentProvider,
    PortalSession, SELF_SERVE_PLANS, Subscription, SubscriptionChange, SubscriptionId,
    WebhookEvent, WebhookRequest,
};

const FAKE_SECRET: &str = "fake-webhook-secret";

#[derive(Clone, Default)]
pub struct MemoryPayments {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    checkouts: Vec<CheckoutRequest>,
    subscriptions: HashMap<SubscriptionId, Subscription>,
}

impl MemoryPayments {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces a Subscription (and so its customer).
    pub fn put_subscription(&self, subscription: Subscription) {
        self.lock()
            .subscriptions
            .insert(subscription.id.clone(), subscription);
    }

    /// Checkouts started so far, in order.
    pub fn checkouts(&self) -> Vec<CheckoutRequest> {
        self.lock().checkouts.clone()
    }

    /// A webhook as the provider would send it for `event`.
    pub fn signed_webhook(&self, event: &WebhookEvent) -> WebhookRequest {
        let body = serde_json::to_string(event).expect("event serializes");
        WebhookRequest {
            signature: Some(signature(&body)),
            body,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn signature(body: &str) -> String {
    let mut h = DefaultHasher::new();
    FAKE_SECRET.hash(&mut h);
    body.hash(&mut h);
    format!("fake-v1={:016x}", h.finish())
}

fn check(plan: &str, quantity: u32) -> Result<(), Error> {
    if !SELF_SERVE_PLANS.contains(&plan) {
        return Err(Error::Invalid(format!("plan {plan} is not self-serve")));
    }
    if quantity == 0 {
        return Err(Error::Invalid("quantity must be at least 1".to_owned()));
    }
    Ok(())
}

#[async_trait]
impl PaymentProvider for MemoryPayments {
    fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error> {
        check(&request.plan, request.quantity)?;
        self.lock().checkouts.push(request.clone());
        Ok(Checkout {
            items: vec![CheckoutItem {
                price_id: format!("pri_fake_{}_{}", request.plan, request.cycle.as_str()),
                quantity: request.quantity,
            }],
            workspace_id: request.workspace_id.clone(),
            customer: match &request.customer_id {
                Some(id) => CheckoutCustomer::Id(id.clone()),
                None => CheckoutCustomer::Email(request.customer_email.clone()),
            },
            discount_code: request.discount_code.clone(),
            locale: Some(request.locale.clone()),
            success_url: request.return_url.clone(),
        })
    }

    async fn change_subscription(
        &self,
        id: &SubscriptionId,
        change: &SubscriptionChange,
    ) -> Result<Subscription, Error> {
        check(&change.plan, change.quantity)?;
        let mut inner = self.lock();
        let s = inner.subscriptions.get_mut(id).ok_or(Error::NotFound)?;
        s.plan = change.plan.clone();
        s.cycle = change.cycle;
        s.quantity = change.quantity;
        Ok(s.clone())
    }

    async fn customer_portal(&self, customer: &CustomerId) -> Result<PortalSession, Error> {
        let known = self
            .lock()
            .subscriptions
            .values()
            .any(|s| &s.customer_id == customer);
        if !known {
            return Err(Error::NotFound);
        }
        Ok(PortalSession {
            url: format!("https://portal.fake.example/{customer}"),
        })
    }

    async fn get_subscription(&self, id: &SubscriptionId) -> Result<Option<Subscription>, Error> {
        Ok(self.lock().subscriptions.get(id).cloned())
    }

    fn verify_webhook(&self, request: &WebhookRequest) -> Result<WebhookEvent, Error> {
        match &request.signature {
            Some(sig) if *sig == signature(&request.body) => {}
            _ => return Err(Error::InvalidSignature),
        }
        serde_json::from_str(&request.body).map_err(|e| Error::Malformed(e.to_string()))
    }
}
