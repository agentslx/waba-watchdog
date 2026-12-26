use async_trait::async_trait;
use shared_entities::entitlements::{EntitlementsChanged, PlanId};

use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::subscription::{Cycle, PaidSubscription};
use crate::domain::entities::usage::Usage;

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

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
    /// `billing.override.set` | `.cleared` | `.expired`.
    pub action: &'static str,
    /// `plan`, `limit.<name>`, `feature.<id>`.
    pub target: String,
    pub workspace_id: String,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    pub reason: Option<String>,
}

/// Usage counters, filled by the domains that own the facts.
#[async_trait]
pub trait UsageRepository: Send + Sync {
    /// Usage of `workspace_id`; monthly counters of `period` (`YYYY-MM`).
    async fn usage(&self, workspace_id: &str, period: &str) -> Result<Usage, StorageError>;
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
    /// Records `event_id`; `false` when it was already recorded.
    async fn claim(&self, event_id: &str, now: i64) -> Result<bool, StorageError>;

    /// Forgets a claim whose processing failed, so a redelivery retries it.
    async fn release(&self, event_id: &str) -> Result<(), StorageError>;
}

/// A checkout to price: the Workspace buys `plan` for `cycle`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutOrder {
    pub workspace_id: String,
    pub plan: PlanId,
    pub cycle: Cycle,
    /// 1, or on Agency the total WABAs.
    pub wabas: u32,
    pub email: String,
    /// Provider customer of an earlier Subscription, reused.
    pub customer_id: Option<String>,
    pub discount_code: Option<String>,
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
    pub payer: Payer,
    pub discount_code: Option<String>,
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
    /// by our checkout.
    pub workspace_id: Option<String>,
    /// `event_at_ms` is the provider's event time.
    pub subscription: PaidSubscription,
}

#[derive(Debug, thiserror::Error)]
pub enum PaymentError {
    #[error("invalid payment request: {0}")]
    Invalid(String),
    #[error("not found at the payment provider")]
    NotFound,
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
    fn checkout(&self, order: &CheckoutOrder) -> Result<CheckoutSession, PaymentError>;

    /// Moves a live Subscription to `plan`/`cycle`/`wabas`, prorated now.
    /// The result's `event_at_ms` is `now_ms`.
    async fn change(
        &self,
        subscription_id: &str,
        plan: PlanId,
        cycle: Cycle,
        wabas: u32,
        now_ms: i64,
    ) -> Result<PaidSubscription, PaymentError>;

    /// URL of the provider's customer portal for `customer_id`.
    async fn portal_url(&self, customer_id: &str) -> Result<String, PaymentError>;

    fn verify_webhook(
        &self,
        signature: Option<&str>,
        body: &str,
    ) -> Result<PaymentEvent, PaymentError>;
}
