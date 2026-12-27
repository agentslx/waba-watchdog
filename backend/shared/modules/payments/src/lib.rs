//! Payment provider port (ADR-0006: Paddle is Merchant of Record).
//!
//! The `billing` feature talks to the provider only through
//! [`PaymentProvider`]: client-side checkout data, Plan change, customer
//! portal, Subscription read, webhook signature check. Plan ids are our ids
//! (`"pro"`, ...); the impl maps them to provider price ids.
//!
//! Impls (cargo features):
//! - `memory` (default): [`MemoryPayments`], a fake for tests and local dev.
//! - `paddle`: [`paddle::Paddle`], Paddle Billing (API v1, Paddle.js overlay
//!   checkout, `Paddle-Signature` webhooks).
//!
//! Price bands (ticket 34): besides the list prices, a provider may hold
//! regional price sets ("bands", e.g. `b`, `c`). A checkout or change names
//! its band; discounts restricted to a Plan cover that Plan in every band.
//!
//! Discounts (ticket 11): create, update, archive, read by id or code. The
//! provider is the source of truth; callers keep copies for display only.
//!
//! Contract suite: `tests/contract.rs` (Seam 3), run against both impls
//! (Paddle against wiremock). Paddle specifics: `tests/paddle.rs`.

#[cfg(feature = "memory")]
mod memory;
#[cfg(feature = "paddle")]
pub mod paddle;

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
string_id!(DiscountId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingCycle {
    Monthly,
    Annual,
}

impl BillingCycle {
    pub fn as_str(self) -> &'static str {
        match self {
            BillingCycle::Monthly => "monthly",
            BillingCycle::Annual => "annual",
        }
    }
}

/// Plans that can be bought self-serve.
pub const SELF_SERVE_PLANS: [&str; 3] = ["starter", "pro", "agency"];

/// Start of a client-side checkout (Paddle.js overlay) for one Plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutRequest {
    /// Passed through as custom data; comes back on the Subscription.
    pub workspace_id: String,
    /// Opaque proof made by the caller that it opened this checkout for
    /// `workspace_id` (custom data `workspace_token`; comes back on the
    /// Subscription). The browser can set any custom data, so the caller
    /// checks it on every webhook.
    pub workspace_token: String,
    /// Our Plan id (`starter`, `pro`, `agency`).
    pub plan: String,
    pub cycle: BillingCycle,
    /// 1, or on Agency the total number of WABAs (at least the included ones).
    pub quantity: u32,
    /// Regional price set (lowercase id, e.g. `"b"`); `None` = list prices.
    /// The caller decides it (never the browser); see
    /// [`PaymentProvider::offers`].
    pub price_band: Option<String>,
    pub customer_email: String,
    /// Existing provider customer, if the Workspace already has one.
    pub customer_id: Option<CustomerId>,
    pub discount_code: Option<String>,
    /// A discount applied by id (no code shown to the buyer), e.g. the
    /// founding-member offer. At most one of `discount_code` / `discount_id`.
    pub discount_id: Option<DiscountId>,
    /// App locale tag (`vi`, `pt-BR`) for the checkout UI.
    pub locale: String,
    /// Where the provider sends the user back.
    pub return_url: String,
}

/// One checkout line: provider price id and units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutItem {
    pub price_id: String,
    pub quantity: u32,
}

/// Who pays: an existing provider customer, or a new one by email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutCustomer {
    Id(CustomerId),
    Email(String),
}

/// What the browser needs to open the provider's checkout
/// (`Paddle.Checkout.open`). Nothing exists at the provider until the
/// customer pays; the Subscription then arrives by webhook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub items: Vec<CheckoutItem>,
    /// Custom data of the checkout (`workspace_id`, `workspace_token`).
    pub workspace_id: String,
    pub workspace_token: String,
    pub customer: CheckoutCustomer,
    pub discount_code: Option<String>,
    /// Paddle.js `discountId`.
    pub discount_id: Option<DiscountId>,
    /// Checkout UI language in the provider's codes; `None` = browser default.
    pub locale: Option<String>,
    /// Where the provider sends the user after paying.
    pub success_url: String,
}

/// New Plan, cycle or WABA count for a live Subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionChange {
    pub plan: String,
    pub cycle: BillingCycle,
    /// As in [`CheckoutRequest::quantity`].
    pub quantity: u32,
    /// As in [`CheckoutRequest::price_band`].
    pub price_band: Option<String>,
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
    /// From the checkout's custom data (set by the browser: not trusted
    /// until `workspace_token` is checked).
    pub workspace_id: Option<String>,
    /// From the checkout's custom data ([`CheckoutRequest::workspace_token`]).
    #[serde(default)]
    pub workspace_token: Option<String>,
    /// Our Plan id.
    pub plan: String,
    pub cycle: BillingCycle,
    pub status: SubscriptionStatus,
    /// 1, or on Agency the total number of WABAs (included + extra).
    pub quantity: u32,
    /// Unix seconds.
    pub current_period_ends_at: Option<i64>,
    pub cancel_at_period_end: bool,
    /// Discount on the Subscription (Paddle `discount.id`), if any.
    #[serde(default)]
    pub discount_id: Option<DiscountId>,
}

/// How much a discount takes off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscountAmount {
    /// Whole percent, 1..=100 (Paddle fractions are rounded on read).
    Percent(u32),
    /// Fixed amount in the currency's lowest unit (cents), ISO 4217 code.
    Flat { cents: u64, currency: String },
}

/// One Plan and billing cycle a discount is restricted to. The impl maps it
/// to provider price ids (Agency: base and per-WABA prices of that cycle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlanPrice {
    /// Our Plan id (`starter`, `pro`, `agency`).
    pub plan: &'static str,
    pub cycle: BillingCycle,
}

impl PlanPrice {
    /// `None` when `plan` is not self-serve.
    pub fn new(plan: &str, cycle: BillingCycle) -> Option<Self> {
        SELF_SERVE_PLANS
            .into_iter()
            .find(|p| *p == plan)
            .map(|plan| PlanPrice { plan, cycle })
    }
}

/// What to create or set on a discount (all fields are written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountDraft {
    /// Redeemable code (`[A-Za-z0-9]{1,32}`, case-insensitive). `None`: the
    /// provider makes a random one; apply it by id instead.
    pub code: Option<String>,
    /// Internal description (1..=500 chars), never shown to buyers.
    pub description: String,
    pub amount: DiscountAmount,
    /// `false`: first payment only.
    pub recur: bool,
    /// With `recur`: number of billing periods; `None` = every renewal.
    pub recurring_intervals: Option<u32>,
    /// Total redemptions across all buyers; `None` = unlimited.
    pub usage_limit: Option<u32>,
    /// Empty = every price.
    pub restrict_to: Vec<PlanPrice>,
    /// Unix seconds; `None` = never.
    pub expires_at: Option<i64>,
    /// Free-text internal note kept with the discount (custom data).
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscountStatus {
    Active,
    /// Unusable (our "expire").
    Archived,
}

/// A discount as the provider holds it (source of truth).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discount {
    pub id: DiscountId,
    pub status: DiscountStatus,
    pub code: Option<String>,
    pub description: String,
    pub amount: DiscountAmount,
    pub recur: bool,
    pub recurring_intervals: Option<u32>,
    pub usage_limit: Option<u32>,
    pub restrict_to: Vec<PlanPrice>,
    pub expires_at: Option<i64>,
    pub note: Option<String>,
    /// Completed transactions that used it (counted by the provider).
    pub times_used: u32,
    /// Unix seconds.
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookEventType {
    SubscriptionCreated,
    SubscriptionUpdated,
    SubscriptionCanceled,
    SubscriptionPastDue,
    TransactionCompleted,
    TransactionPaymentFailed,
    /// Any other type (`subscription.activated`, ...). A `subscription.*`
    /// type still carries the Subscription.
    Other(String),
}

/// A verified provider webhook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookEvent {
    /// Provider event id: dedupe redeliveries by it.
    pub id: String,
    pub event_type: WebhookEventType,
    /// Unix milliseconds. Order events by this, not by arrival.
    pub occurred_at_ms: i64,
    /// The full Subscription for `subscription.*` events; `None` otherwise.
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
    /// Bad input (unknown Plan, wrong quantity, ...). Not retryable.
    #[error("invalid payment request: {0}")]
    Invalid(String),
    #[error("not found")]
    NotFound,
    /// The value must be unique and is taken (a discount code).
    #[error("conflict: {0}")]
    Conflict(String),
    /// Missing, wrong or stale signature: answer 401, never process.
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
    /// The provider has prices for `plan` and `cycle` in `price_band`
    /// (`None` = list prices, always complete). Agency counts only with its
    /// per-WABA prices. No I/O.
    fn offers(&self, plan: &str, cycle: BillingCycle, price_band: Option<&str>) -> bool;

    /// Validates the request and prices it in provider price ids (of
    /// `price_band`; `Invalid` when that band has no such price). No I/O.
    fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error>;

    /// Switches a live Subscription to another Plan, cycle or quantity,
    /// prorated immediately. Returns the updated Subscription.
    async fn change_subscription(
        &self,
        id: &SubscriptionId,
        change: &SubscriptionChange,
    ) -> Result<Subscription, Error>;

    async fn customer_portal(&self, customer: &CustomerId) -> Result<PortalSession, Error>;

    /// `None` when the provider does not know the id.
    async fn get_subscription(&self, id: &SubscriptionId) -> Result<Option<Subscription>, Error>;

    /// Checks the signature over the exact body, then parses it. No I/O.
    fn verify_webhook(&self, request: &WebhookRequest) -> Result<WebhookEvent, Error>;

    /// Creates a discount usable at checkout. `Conflict` when the code is
    /// taken.
    async fn create_discount(&self, draft: &DiscountDraft) -> Result<Discount, Error>;

    /// Replaces every field of a discount (status unchanged).
    async fn update_discount(
        &self,
        id: &DiscountId,
        draft: &DiscountDraft,
    ) -> Result<Discount, Error>;

    /// Makes a discount unusable (status `Archived`). Idempotent.
    async fn archive_discount(&self, id: &DiscountId) -> Result<Discount, Error>;

    async fn get_discount(&self, id: &DiscountId) -> Result<Option<Discount>, Error>;

    /// The discount with `code` (case-insensitive), active or archived.
    async fn find_discount(&self, code: &str) -> Result<Option<Discount>, Error>;
}

/// `[A-Za-z0-9]{1,32}`: what the provider accepts as a code.
pub fn valid_discount_code(code: &str) -> bool {
    (1..=32).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}
