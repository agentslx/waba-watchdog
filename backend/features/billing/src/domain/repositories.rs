use async_trait::async_trait;
use shared_entities::entitlements::{EntitlementsChanged, PlanId};
use shared_entities::regional_band::BandCountries;

use crate::domain::entities::discount::{Discount, DiscountRecord, DiscountTerms};
use crate::domain::entities::founding::{FoundingOffer, SeatClaim};
use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::regional_band::Band;
use crate::domain::entities::subscription::{Cycle, PaidSubscription};
use crate::domain::entities::usage::Usage;

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

/// Reading one page of a list.
#[derive(Debug, thiserror::Error)]
pub enum PageError {
    /// The cursor is not one this list handed out.
    #[error("invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// One read-modify-write step: returns `true` when it changed the state.
pub type Change<'a> = &'a (dyn Fn(&mut PlanState) -> bool + Send + Sync);

/// Plan state per Workspace.
#[async_trait]
pub trait PlanStateRepository: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Result<Option<PlanState>, StorageError>;

    /// Stores `state` unless the Workspace already has one. Returns the
    /// stored state and whether this call created it.
    async fn create_if_absent(&self, state: &PlanState) -> Result<(PlanState, bool), StorageError>;

    /// Applies `change` with optimistic concurrency (retries on conflict).
    /// Returns the new state when `change` changed something.
    async fn update(
        &self,
        workspace_id: &str,
        change: Change<'_>,
    ) -> Result<Option<PlanState>, StorageError>;

    /// Workspaces whose recorded trial ended at or before `now`, at most
    /// `limit`, oldest end first.
    async fn overdue_trials(&self, now: i64, limit: usize) -> Result<Vec<PlanState>, StorageError>;

    /// Like `update`, but `change` also returns the audit records of the
    /// change; state and audit records are written together or not at all.
    /// An empty list means "no change" (nothing written).
    async fn update_audited(
        &self,
        workspace_id: &str,
        change: AuditedChange<'_>,
    ) -> Result<Option<PlanState>, StorageError>;

    /// Workspaces with an override expired at or before `now`, at most
    /// `limit`, oldest expiry first.
    async fn overdue_overrides(
        &self,
        now: i64,
        limit: usize,
    ) -> Result<Vec<PlanState>, StorageError>;
}

/// One audited read-modify-write step.
pub type AuditedChange<'a> = &'a (dyn Fn(&mut PlanState) -> Vec<AuditRecord> + Send + Sync);

/// An audit entry for a Plan change (written to the shared audit log).
#[derive(Debug, Clone, PartialEq)]
pub struct AuditRecord {
    /// Unix seconds.
    pub at: i64,
    /// `None`: the platform itself (expiry job).
    pub actor: Option<crate::domain::entities::overrides::Admin>,
    /// `billing.override.set` | `.cleared` | `.expired`,
    /// `billing.discount.created` | `.updated` | `.expired`,
    /// `billing.founding.set_up`.
    pub action: &'static str,
    /// `plan`, `limit.<name>`, `feature.<id>`, `discount.<CODE>`, `founding`.
    pub target: String,
    /// `None` for global changes (Discount Codes, founding offer).
    pub workspace_id: Option<String>,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    pub reason: Option<String>,
}

/// Usage counters, filled by the domains that own the facts.
#[async_trait]
pub trait UsageRepository: Send + Sync {
    /// Usage of `workspace_id`; monthly counters of `period` (`YYYY-MM`).
    async fn usage(&self, workspace_id: &str, period: &str) -> Result<Usage, StorageError>;

    /// Adds `delta` AI Lints to the month of `period`, once per `event_id`
    /// (atomic with its dedupe marker). `false`: already applied.
    async fn add_llm_lints(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        event_id: &str,
        now: i64,
    ) -> Result<bool, StorageError>;
}

/// Announces Entitlement changes (`entitlements.changed`).
#[async_trait]
pub trait EntitlementsPublisher: Send + Sync {
    /// Same change, same event id: safe to repeat.
    async fn publish(&self, change: &EntitlementsChanged) -> Result<(), StorageError>;
}

/// The caller's Workspace, as the `workspace` domain knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerWorkspace {
    pub workspace_id: String,
    /// Unix seconds.
    pub created_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    /// `workspace` refused the caller (401/403) with this error code.
    #[error("refused: {code}")]
    Refused { status: u16, code: String },
    #[error("workspace directory unavailable: {0}")]
    Unavailable(String),
}

#[async_trait]
pub trait WorkspaceDirectory: Send + Sync {
    /// Resolves (and on first call provisions) the Workspace of the user
    /// holding `bearer_token`.
    async fn caller_workspace(&self, bearer_token: &str)
    -> Result<CallerWorkspace, DirectoryError>;
}

/// Provider webhook ids already handled (dedupe of redeliveries).
#[async_trait]
pub trait ProcessedEvents: Send + Sync {
    /// `event_id` was already fully processed.
    async fn is_processed(&self, event_id: &str) -> Result<bool, StorageError>;

    /// Records `event_id` once its processing succeeded. Idempotent.
    async fn mark_processed(&self, event_id: &str, now: i64) -> Result<(), StorageError>;
}

/// Binds a checkout to the Workspace `billing` opened it for. The browser
/// passes the checkout's custom data to the provider and could change it, so
/// a webhook's `workspace_id` counts only with a valid token.
pub trait CheckoutBinding: Send + Sync {
    fn token(&self, workspace_id: &str) -> String;
    fn verify(&self, workspace_id: &str, token: &str) -> bool;
}

/// A checkout to price: the Workspace buys `plan` for `cycle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutOrder {
    pub workspace_id: String,
    /// [`CheckoutBinding::token`] of `workspace_id`.
    pub workspace_token: String,
    pub plan: PlanId,
    pub cycle: Cycle,
    /// 1, or on Agency the total WABAs.
    pub wabas: u32,
    /// Regional Band whose prices are charged (decided server-side).
    pub band: Band,
    pub email: String,
    /// Provider customer of an earlier Subscription, reused.
    pub customer_id: Option<String>,
    pub discount_code: Option<String>,
    /// Applied by id (founding-member offer); never together with a code.
    pub discount_id: Option<String>,
    pub locale: String,
    pub success_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutLine {
    pub price_id: String,
    pub quantity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payer {
    CustomerId(String),
    Email(String),
}

/// What the browser passes to the provider's checkout (Paddle.js).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutSession {
    pub items: Vec<CheckoutLine>,
    pub workspace_id: String,
    pub workspace_token: String,
    pub payer: Payer,
    pub discount_code: Option<String>,
    pub discount_id: Option<String>,
    pub locale: Option<String>,
    pub success_url: String,
}

/// A verified provider webhook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentEvent {
    pub id: String,
    /// Provider event type, for logs.
    pub kind: String,
    /// Set for Subscription events.
    pub subscription: Option<SubscriptionEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionEvent {
    /// From the checkout's custom data; `None` for Subscriptions not made
    /// by our checkout. Untrusted until `workspace_token` is verified.
    pub workspace_id: Option<String>,
    pub workspace_token: Option<String>,
    /// `event_at_ms` is the provider's event time.
    pub subscription: PaidSubscription,
    /// Provider discount on the Subscription, if any.
    pub discount_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum PaymentError {
    #[error("invalid payment request: {0}")]
    Invalid(String),
    #[error("not found at the payment provider")]
    NotFound,
    /// A unique value (discount code) is taken.
    #[error("conflict at the payment provider: {0}")]
    Conflict(String),
    #[error("invalid webhook signature")]
    InvalidSignature,
    #[error("unreadable webhook: {0}")]
    Malformed(String),
    #[error("payment provider unavailable: {0}")]
    Unavailable(String),
}

/// The payment provider (Paddle) as `billing` needs it.
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    /// The provider has prices for `plan` on `cycle` in `band`. No I/O.
    fn offers(&self, plan: PlanId, cycle: Cycle, band: Band) -> bool;

    fn checkout(&self, order: &CheckoutOrder) -> Result<CheckoutSession, PaymentError>;

    /// Moves a live Subscription to `plan`/`cycle`/`wabas` at `band`'s
    /// prices, prorated now. The result's `event_at_ms` is `stamp_ms`
    /// (ordering against webhooks).
    async fn change(
        &self,
        subscription_id: &str,
        plan: PlanId,
        cycle: Cycle,
        wabas: u32,
        band: Band,
        stamp_ms: i64,
    ) -> Result<PaidSubscription, PaymentError>;

    /// URL of the provider's customer portal for `customer_id`.
    async fn portal_url(&self, customer_id: &str) -> Result<String, PaymentError>;

    fn verify_webhook(
        &self,
        signature: Option<&str>,
        body: &str,
    ) -> Result<PaymentEvent, PaymentError>;

    /// Creates a discount; `Conflict` when the code is taken.
    async fn create_discount(&self, terms: &DiscountTerms) -> Result<Discount, PaymentError>;

    /// Replaces the terms of discount `id`.
    async fn update_discount(
        &self,
        id: &str,
        terms: &DiscountTerms,
    ) -> Result<Discount, PaymentError>;

    /// Makes discount `id` unusable. Idempotent.
    async fn archive_discount(&self, id: &str) -> Result<Discount, PaymentError>;

    async fn get_discount(&self, id: &str) -> Result<Option<Discount>, PaymentError>;

    /// The discount with `code` (any case), active or not.
    async fn find_discount(&self, code: &str) -> Result<Option<Discount>, PaymentError>;
}

/// One page of the Discount Code list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountPage {
    pub items: Vec<DiscountRecord>,
    /// Opaque; `None` on the last page.
    pub next_cursor: Option<String>,
}

/// Local copy of Discount Codes for the admin list (display only; the
/// provider is the source of truth).
#[async_trait]
pub trait DiscountRepository: Send + Sync {
    /// Newest first.
    async fn list(&self, limit: usize, cursor: Option<&str>) -> Result<DiscountPage, PageError>;

    async fn get(&self, id: &str) -> Result<Option<DiscountRecord>, StorageError>;

    /// Stores `record`, with `audit` (if any) in the same write.
    async fn save(
        &self,
        record: &DiscountRecord,
        audit: Option<AuditRecord>,
    ) -> Result<(), StorageError>;
}

/// The founding-member offer: its provider discount and the seat counter.
#[async_trait]
pub trait FoundingRepository: Send + Sync {
    async fn offer(&self) -> Result<Option<FoundingOffer>, StorageError>;

    /// Records the offer with `audit` unless one exists. `false` when it
    /// already existed (nothing written).
    async fn set_up(
        &self,
        offer: &FoundingOffer,
        at: i64,
        audit: AuditRecord,
    ) -> Result<bool, StorageError>;

    /// Whether `workspace_id` holds a founding seat.
    async fn is_member(&self, workspace_id: &str) -> Result<bool, StorageError>;

    /// Gives `workspace_id` a seat and counts it, atomically, once per
    /// Workspace and only while `claimed < limit` (the counter never passes
    /// the limit, also under concurrent claims).
    async fn claim(
        &self,
        workspace_id: &str,
        subscription_id: &str,
        at: i64,
    ) -> Result<SeatClaim, StorageError>;
}

/// The newest countries of each Workspace's monitored Phone Numbers (input
/// of its Regional Band).
#[async_trait]
pub trait BandCountriesRepository: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Result<Option<BandCountries>, StorageError>;

    /// Stores `countries` unless a snapshot with a later `as_of` is stored
    /// (out-of-order and redelivered events are safe). Same `as_of`: the
    /// later write wins.
    async fn save_if_newer(&self, countries: &BandCountries) -> Result<(), StorageError>;
}
