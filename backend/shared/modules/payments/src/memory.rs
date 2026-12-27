//! In-memory fake provider. Price ids are `pri_fake_<plan>_<cycle>` (one
//! item, quantity as requested), `pri_fake_<plan>_<cycle>_<band>` in a price
//! band. Every band is offered unless [`MemoryPayments::set_price_bands`]
//! limits them. Webhook bodies are the JSON of
//! [`WebhookEvent`], signed with a fake keyed hash (not cryptographic: tests
//! only). Discounts get ids `dsc_fake_<n>`; codes are unique ignoring case;
//! a discount made without a code gets `FAKE<n>`. `times_used` only moves
//! with [`MemoryPayments::redeem_discount`].

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use infra_clock::{SharedClock, SystemClock};

use crate::{
    BillingCycle, Checkout, CheckoutCustomer, CheckoutItem, CheckoutRequest, CustomerId, Discount, DiscountDraft,
    DiscountId, DiscountStatus, Error, PaymentProvider, PortalSession, SELF_SERVE_PLANS,
    Subscription, SubscriptionChange, SubscriptionId, WebhookEvent, WebhookRequest,
};

const FAKE_SECRET: &str = "fake-webhook-secret";

#[derive(Clone)]
pub struct MemoryPayments {
    inner: Arc<Mutex<Inner>>,
    clock: SharedClock,
}

impl Default for MemoryPayments {
    fn default() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }
}

#[derive(Default)]
struct Inner {
    checkouts: Vec<CheckoutRequest>,
    changes: Vec<(SubscriptionId, SubscriptionChange)>,
    /// `None`: every band is offered.
    price_bands: Option<Vec<String>>,
    subscriptions: HashMap<SubscriptionId, Subscription>,
    /// In creation order.
    discounts: Vec<Discount>,
}

impl MemoryPayments {
    pub fn new() -> Self {
        Self::default()
    }

    /// Discount times come from `clock`.
    pub fn with_clock(clock: SharedClock) -> Self {
        MemoryPayments {
            inner: Arc::default(),
            clock,
        }
    }

    /// A completed purchase used discount `id` (`times_used` + 1).
    pub fn redeem_discount(&self, id: &DiscountId) {
        if let Some(d) = self.lock().discounts.iter_mut().find(|d| &d.id == id) {
            d.times_used += 1;
        }
    }

    /// Every discount, oldest first.
    pub fn discounts(&self) -> Vec<Discount> {
        self.lock().discounts.clone()
    }

    /// Adds or replaces a Subscription (and so its customer).
    pub fn put_subscription(&self, subscription: Subscription) {
        self.lock()
            .subscriptions
            .insert(subscription.id.clone(), subscription);
    }

    /// Only these price bands (plus list prices) are offered from now on.
    pub fn set_price_bands(&self, bands: &[&str]) {
        self.lock().price_bands = Some(bands.iter().map(|b| (*b).to_owned()).collect());
    }

    /// Subscription changes asked for so far, in order.
    pub fn changes(&self) -> Vec<(SubscriptionId, SubscriptionChange)> {
        self.lock().changes.clone()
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

impl MemoryPayments {
    fn check_band(&self, plan: &str, band: Option<&str>) -> Result<(), Error> {
        match band {
            Some(b) if !self.band_offered(b) => {
                Err(Error::Invalid(format!("no {plan} price in band {b}")))
            }
            _ => Ok(()),
        }
    }

    fn band_offered(&self, band: &str) -> bool {
        self.lock()
            .price_bands
            .as_ref()
            .is_none_or(|bands| bands.iter().any(|b| b == band))
    }
}

#[async_trait]
impl PaymentProvider for MemoryPayments {
    fn offers(&self, plan: &str, _cycle: BillingCycle, price_band: Option<&str>) -> bool {
        SELF_SERVE_PLANS.contains(&plan) && price_band.is_none_or(|b| self.band_offered(b))
    }

    fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error> {
        check(&request.plan, request.quantity)?;
        self.check_band(&request.plan, request.price_band.as_deref())?;
        self.lock().checkouts.push(request.clone());
        let band = request
            .price_band
            .as_deref()
            .map(|b| format!("_{b}"))
            .unwrap_or_default();
        Ok(Checkout {
            items: vec![CheckoutItem {
                price_id: format!(
                    "pri_fake_{}_{}{band}",
                    request.plan,
                    request.cycle.as_str()
                ),
                quantity: request.quantity,
            }],
            workspace_id: request.workspace_id.clone(),
            workspace_token: request.workspace_token.clone(),
            customer: match &request.customer_id {
                Some(id) => CheckoutCustomer::Id(id.clone()),
                None => CheckoutCustomer::Email(request.customer_email.clone()),
            },
            discount_code: request.discount_code.clone(),
            discount_id: request.discount_id.clone(),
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
        self.check_band(&change.plan, change.price_band.as_deref())?;
        let mut inner = self.lock();
        inner.changes.push((id.clone(), change.clone()));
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

    async fn create_discount(&self, draft: &DiscountDraft) -> Result<Discount, Error> {
        check_draft(draft)?;
        let now = self.clock.now();
        let mut inner = self.lock();
        if let Some(code) = &draft.code
            && taken(&inner.discounts, code, None)
        {
            return Err(Error::Conflict(format!("code {code} is taken")));
        }
        let n = inner.discounts.len() + 1;
        let d = Discount {
            id: DiscountId::new(format!("dsc_fake_{n}")),
            status: DiscountStatus::Active,
            code: Some(draft.code.clone().unwrap_or_else(|| format!("FAKE{n}"))),
            times_used: 0,
            created_at: now,
            updated_at: now,
            ..fields(draft)
        };
        inner.discounts.push(d.clone());
        Ok(d)
    }

    async fn update_discount(
        &self,
        id: &DiscountId,
        draft: &DiscountDraft,
    ) -> Result<Discount, Error> {
        check_draft(draft)?;
        let now = self.clock.now();
        let mut inner = self.lock();
        if let Some(code) = &draft.code
            && taken(&inner.discounts, code, Some(id))
        {
            return Err(Error::Conflict(format!("code {code} is taken")));
        }
        let d = inner
            .discounts
            .iter_mut()
            .find(|d| &d.id == id)
            .ok_or(Error::NotFound)?;
        *d = Discount {
            id: d.id.clone(),
            status: d.status,
            code: draft.code.clone().or_else(|| d.code.clone()),
            times_used: d.times_used,
            created_at: d.created_at,
            updated_at: now,
            ..fields(draft)
        };
        Ok(d.clone())
    }

    async fn archive_discount(&self, id: &DiscountId) -> Result<Discount, Error> {
        let now = self.clock.now();
        let mut inner = self.lock();
        let d = inner
            .discounts
            .iter_mut()
            .find(|d| &d.id == id)
            .ok_or(Error::NotFound)?;
        if d.status != DiscountStatus::Archived {
            d.status = DiscountStatus::Archived;
            d.updated_at = now;
        }
        Ok(d.clone())
    }

    async fn get_discount(&self, id: &DiscountId) -> Result<Option<Discount>, Error> {
        Ok(self.lock().discounts.iter().find(|d| &d.id == id).cloned())
    }

    async fn find_discount(&self, code: &str) -> Result<Option<Discount>, Error> {
        Ok(self
            .lock()
            .discounts
            .iter()
            .find(|d| {
                d.code
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(code))
            })
            .cloned())
    }
}

fn taken(discounts: &[Discount], code: &str, except: Option<&DiscountId>) -> bool {
    discounts.iter().any(|d| {
        Some(&d.id) != except
            && d.code
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(code))
    })
}

fn check_draft(d: &DiscountDraft) -> Result<(), Error> {
    if d.code
        .as_deref()
        .is_some_and(|c| !crate::valid_discount_code(c))
    {
        return Err(Error::Invalid(
            "discount code must be 1-32 letters or digits".to_owned(),
        ));
    }
    if d.description.is_empty() || d.description.chars().count() > 500 {
        return Err(Error::Invalid(
            "description must be 1-500 characters".to_owned(),
        ));
    }
    match &d.amount {
        crate::DiscountAmount::Percent(p) if !(1..=100).contains(p) => {
            Err(Error::Invalid("percent must be 1-100".to_owned()))
        }
        crate::DiscountAmount::Flat { cents: 0, .. } => {
            Err(Error::Invalid("amount must be positive".to_owned()))
        }
        _ => Ok(()),
    }
}

/// The drafted fields; identity, status and counters are set by the caller.
fn fields(d: &DiscountDraft) -> Discount {
    Discount {
        id: DiscountId::new(""),
        status: DiscountStatus::Active,
        code: d.code.clone(),
        description: d.description.clone(),
        amount: d.amount.clone(),
        recur: d.recur,
        recurring_intervals: if d.recur { d.recurring_intervals } else { None },
        usage_limit: d.usage_limit,
        restrict_to: d.restrict_to.clone(),
        expires_at: d.expires_at,
        note: d.note.clone(),
        times_used: 0,
        created_at: 0,
        updated_at: 0,
    }
}
