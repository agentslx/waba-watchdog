//! In-memory fake provider. Webhook bodies are the JSON of [`WebhookEvent`],
//! signed with a fake keyed hash (not cryptographic: tests only).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::{
    Checkout, CheckoutRequest, CustomerId, Error, PaymentProvider, PortalSession, Subscription,
    SubscriptionId, WebhookEvent, WebhookRequest,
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

#[async_trait]
impl PaymentProvider for MemoryPayments {
    async fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error> {
        if request.quantity == 0 {
            return Err(Error::Invalid("quantity must be at least 1".to_owned()));
        }
        let mut inner = self.lock();
        inner.checkouts.push(request.clone());
        let id = format!("chk_fake_{}", inner.checkouts.len());
        Ok(Checkout {
            url: format!("https://checkout.fake.example/{id}"),
            id,
        })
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
