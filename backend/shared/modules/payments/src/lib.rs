//! Payment provider port (ADR-0006: Paddle is Merchant of Record).
//!
//! The `billing` feature talks to the provider only through
//! [`PaymentProvider`]: hosted checkout, customer portal, Subscription read,
//! webhook signature check. Plan ids are our ids (`"pro"`, ...); the impl maps
//! them to provider price ids.
//!
//! Impls (cargo features):
//! - `memory` (default): [`MemoryPayments`], a fake for tests and local dev.
//! - `paddle`: Paddle Billing API (ticket 10).
//!
//! Contract suite: `tests/contract.rs` (Seam 3).

#[cfg(feature = "memory")]
mod memory;

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[cfg(feature = "memory")]
pub use memory::MemoryPayments;

macro_rules! string_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

string_id!(CustomerId);
string_id!(SubscriptionId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingCycle {
    Monthly,
    Annual,
}

/// Start of a hosted checkout for one Plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutRequest {
    /// Passed through as custom data; comes back on the Subscription.
    pub workspace_id: String,
    /// Our Plan id (`starter`, `pro`, `agency`).
    pub plan: String,
    pub cycle: BillingCycle,
    /// Units: 1, or the number of client WABAs on Agency.
    pub quantity: u32,
    pub customer_email: String,
    /// Existing provider customer, if the Workspace already has one.
    pub customer_id: Option<CustomerId>,
    pub discount_code: Option<String>,
    /// App locale tag (`vi`, `pt-BR`) for the checkout UI.
    pub locale: String,
    /// Where the provider sends the user back.
    pub return_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub id: String,
    pub url: String,
}

/// Hosted page where the customer manages payment method, invoices, cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalSession {
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionStatus {
    Trialing,
    Active,
    PastDue,
    Paused,
    Canceled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub id: SubscriptionId,
    pub customer_id: CustomerId,
    /// From the checkout's custom data.
    pub workspace_id: Option<String>,
    /// Our Plan id.
    pub plan: String,
    pub cycle: BillingCycle,
    pub status: SubscriptionStatus,
    pub quantity: u32,
    /// Unix seconds.
    pub current_period_ends_at: Option<i64>,
    pub cancel_at_period_end: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookEventType {
    SubscriptionCreated,
    SubscriptionUpdated,
    SubscriptionCanceled,
    SubscriptionPastDue,
    TransactionCompleted,
    /// Any type we do not handle (kept for logging; handlers ignore it).
    Other(String),
}

/// A verified provider webhook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookEvent {
    /// Provider event id: dedupe redeliveries by it.
    pub id: String,
    pub event_type: WebhookEventType,
    /// Unix seconds. Order events by this, not by arrival.
    pub occurred_at: i64,
    pub subscription: Option<Subscription>,
}

/// Raw webhook as received: the signature header and the exact body bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookRequest {
    /// Value of the provider signature header (`Paddle-Signature`).
    pub signature: Option<String>,
    pub body: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Bad input (unknown Plan, zero quantity, ...). Not retryable.
    #[error("invalid payment request: {0}")]
    Invalid(String),
    #[error("not found")]
    NotFound,
    /// Missing, wrong or stale signature: answer 401/400, never process.
    #[error("invalid webhook signature")]
    InvalidSignature,
    /// Signed, but not a body we can read.
    #[error("unreadable webhook: {0}")]
    Malformed(String),
    /// Provider unreachable or 5xx. Retryable.
    #[error("payment provider: {0}")]
    Backend(String),
}

#[async_trait]
pub trait PaymentProvider: Send + Sync {
    async fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error>;

    async fn customer_portal(&self, customer: &CustomerId) -> Result<PortalSession, Error>;

    /// `None` when the provider does not know the id.
    async fn get_subscription(&self, id: &SubscriptionId) -> Result<Option<Subscription>, Error>;

    /// Checks the signature over the exact body, then parses it. No I/O.
    fn verify_webhook(&self, request: &WebhookRequest) -> Result<WebhookEvent, Error>;
}
