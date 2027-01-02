//! Ports the use cases need; impls in `data`.

use async_trait::async_trait;

use shared_entities::budget::{BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};

use crate::domain::entities::bsp_invoice::BspInvoice;
use crate::domain::entities::budget::Budget;
use crate::domain::entities::fx::FxRate;
use crate::domain::entities::message_billing::MessageBilling;
use crate::domain::entities::meta_spend::{MetaReportedDay, MetaToken, SourceMode};
use crate::domain::entities::rate_card::RateCard;

#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    /// A version with this id is already stored.
    #[error("rate card version exists")]
    Exists,
    #[error("storage: {0}")]
    Storage(String),
    /// An external source (e.g. FX rates) is unavailable or gave a bad answer.
    #[error("source unavailable: {0}")]
    Unavailable(String),
}

/// Every Rate Card version (a few dozen at most, one small item each).
#[async_trait]
pub trait RateCardRepository: Send + Sync {
    async fn all(&self) -> Result<Vec<RateCard>, RepoError>;

    /// Stores a new version (never overwrites: `Exists`). An upload (with
    /// `uploaded_by`) is written together with its audit entry.
    async fn add(&self, card: &RateCard) -> Result<(), RepoError>;
}

/// Settings of a Workspace needed by spend (time zone for local dates,
/// currency for rows without a rate-card currency).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSettingsInfo {
    pub timezone: String,
    pub currency: String,
}

/// A dimension of the spend counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    Total,
    Waba,
    Phone,
    Market,
    Category,
}

impl Dimension {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Total => "total",
            Self::Waba => "waba",
            Self::Phone => "phone",
            Self::Market => "market",
            Self::Category => "category",
        }
    }

    /// Dimensions a user can break down by (not `total`).
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "waba" => Self::Waba,
            "phone" => Self::Phone,
            "market" => Self::Market,
            "category" => Self::Category,
            _ => return None,
        })
    }
}

/// Service-message counter increment (per Workspace + Phone Number + UTC
/// month).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceAdd {
    pub phone_number_id: String,
    pub month: String,
}

/// How one counter row changes by one billed message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayAdd {
    pub date: String,
    pub dimension: Dimension,
    pub value: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
}

/// Largest day range one `day_totals` call answers.
pub const MAX_DAYS_RANGE: i64 = 400;

/// One day's total for one currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayTotal {
    pub date: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
}

/// One breakdown row (value + currency).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakdownRow {
    pub value: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
}

/// Per-message billing state and daily counters.
#[async_trait]
pub trait SpendStore: Send + Sync {
    async fn message(
        &self,
        workspace_id: &str,
        wamid: &str,
    ) -> Result<Option<MessageBilling>, RepoError>;

    /// Stores the state without an outcome. `false`: lost a race or the
    /// message is already billed.
    async fn remember(
        &self,
        workspace_id: &str,
        billing: &MessageBilling,
    ) -> Result<bool, RepoError>;

    /// Writes the final state, adds one to the Service counter (when given)
    /// and updates every day counter, all in one transaction. `false`: lost a
    /// race (the message was billed meanwhile or a counter moved); nothing
    /// was written.
    async fn apply_billing(
        &self,
        workspace_id: &str,
        billing: &MessageBilling,
        service: Option<&ServiceAdd>,
        day_adds: &[DayAdd],
    ) -> Result<bool, RepoError>;

    async fn service_count(
        &self,
        workspace_id: &str,
        phone_number_id: &str,
        month: &str,
    ) -> Result<u64, RepoError>;

    async fn day_totals(
        &self,
        workspace_id: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<DayTotal>, RepoError>;

    async fn breakdown(
        &self,
        workspace_id: &str,
        date: &str,
        dimension: Dimension,
    ) -> Result<Vec<BreakdownRow>, RepoError>;
}

/// Global daily FX rates (base EUR), one row per date (ticket 30).
#[async_trait]
pub trait FxRateRepository: Send + Sync {
    /// The row stored for this exact date.
    async fn rate_on(&self, date: &str) -> Result<Option<FxRate>, RepoError>;

    /// The newest row dated at or before `date`.
    async fn latest_at_or_before(&self, date: &str) -> Result<Option<FxRate>, RepoError>;

    /// Stores `rate` for its date. `false` when that date already exists
    /// (never overwrites).
    async fn add(&self, rate: &FxRate) -> Result<bool, RepoError>;
}

/// External source of daily FX rates (Frankfurter in production).
#[async_trait]
pub trait FxRateSource: Send + Sync {
    async fn daily(&self, date: &str) -> Result<FxRate, RepoError>;
}

/// One connected WABA (display list of Budget settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WabaInfo {
    pub waba_id: String,
    pub name: Option<String>,
}

/// The caller's Workspace and its settings (owned by `workspace`).
#[async_trait]
pub trait WorkspaceInfo: Send + Sync {
    async fn settings_of(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceSettingsInfo>, RepoError>;

    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, RepoError>;

    /// The caller's Workspace and whether they own it.
    async fn membership(&self, user_id: &str) -> Result<Option<(String, bool)>, RepoError> {
        Ok(self.workspace_of(user_id).await?.map(|ws| (ws, false)))
    }

    /// Connected WABAs of the Workspace (Budget settings UI). Empty when
    /// the feature has no read model for them.
    async fn wabas_of(&self, _workspace_id: &str) -> Result<Vec<WabaInfo>, RepoError> {
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------
// Daily Budgets and threshold alerts (ticket 32).
// ---------------------------------------------------------------------------

/// Per-Workspace Budgets, the once-per-day threshold markers and the
/// evaluation ports.
#[async_trait]
pub trait BudgetRepository: Send + Sync {
    /// Every Budget of the Workspace (Workspace scope and WABA scopes).
    async fn all(&self, workspace_id: &str) -> Result<Vec<Budget>, RepoError>;

    async fn get(
        &self,
        workspace_id: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
    ) -> Result<Option<Budget>, RepoError>;

    async fn put(&self, budget: &Budget) -> Result<(), RepoError>;

    async fn remove(
        &self,
        workspace_id: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
    ) -> Result<(), RepoError>;

    /// The threshold marker of this Workspace, local day, scope and level.
    async fn fired(
        &self,
        workspace_id: &str,
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
    ) -> Result<bool, RepoError>;

    /// Writes the fired marker if absent. `false` when it already existed.
    #[allow(clippy::too_many_arguments)] // one marker key: workspace, day, scope, WABA, level, percent, time
    async fn mark_fired(
        &self,
        workspace_id: &str,
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
        threshold_percent: i64,
        at: i64,
    ) -> Result<bool, RepoError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetThresholdPercentages {
    pub warning: i64,
    pub exceeded: i64,
}

/// Effective Budget percentage thresholds of a Workspace (Alert Threshold
/// values: Workspace override > admin default > code default).
#[async_trait]
pub trait BudgetThresholds: Send + Sync {
    async fn percentages(
        &self,
        workspace_id: &str,
    ) -> Result<BudgetThresholdPercentages, RepoError>;
}

/// Publishes a Budget threshold signal to `alerts`.
#[async_trait]
pub trait BudgetSignalPublisher: Send + Sync {
    async fn publish(&self, signal: &BudgetThresholdReached) -> Result<(), RepoError>;
}

// ---------------------------------------------------------------------------
// Pricing analytics polling and reconciliation (ticket 31).
// ---------------------------------------------------------------------------

/// A connected WABA with a usable token, for `pricing_analytics` polling.
pub struct PricingTarget {
    pub workspace_id: String,
    pub connection_id: String,
    pub waba_id: String,
    pub mode: SourceMode,
    /// The WABA's Meta currency (cost currency of `pricing_analytics`).
    pub currency: Option<String>,
    pub token: MetaToken,
}

/// Every connected WABA with a usable token, page by page (declared index,
/// no scans).
#[async_trait]
pub trait PricingTargets: Send + Sync {
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<PricingTarget>, Option<String>), RepoError>;
}

/// Meta Graph failures of a `pricing_analytics` read.
#[derive(Debug, thiserror::Error)]
pub enum AnalyticsGraphError {
    #[error("token rejected by Meta")]
    InvalidToken,
    #[error("no access to the WABA")]
    NoAccess,
    #[error("rate limited by Meta")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("Meta unavailable: {0}")]
    Unavailable(String),
}

/// One `pricing_analytics` data point (HALF_HOUR bucket), in domain terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsPoint {
    /// Unix seconds of the bucket start (UTC).
    pub start: i64,
    pub country: Option<String>,
    pub pricing_type: Option<String>,
    pub pricing_category: Option<String>,
    pub volume: i64,
    /// Cost in micros of the WABA's Meta currency; `None` when Meta hid it.
    pub cost_micros: Option<i64>,
}

/// Read-only `pricing_analytics` calls with the user's token.
#[async_trait]
pub trait PricingAnalyticsGraph: Send + Sync {
    async fn pricing_analytics(
        &self,
        token: &MetaToken,
        waba_id: &str,
        start: i64,
        end: i64,
    ) -> Result<Vec<AnalyticsPoint>, AnalyticsGraphError>;
}

/// One Category and Market slice added to a Meta-Reported Spend day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaBreakdownAdd {
    pub market: String,
    pub category: String,
    pub volume: i64,
    pub cost_micros: i64,
    pub cost_returned: bool,
}

/// Increment of the stored Meta-Reported Spend of one WABA, local date and
/// currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaDayAdd {
    pub date: String,
    pub currency: String,
    pub volume: i64,
    pub cost_micros: i64,
    pub cost_returned: bool,
    pub breakdown: Vec<MetaBreakdownAdd>,
}

/// Coverage watermark and Meta-Reported Spend storage (ticket 31).
#[async_trait]
pub trait PricingStore: Send + Sync {
    /// `covered_until` of the WABA for `kind` (`pricing_analytics`), if any.
    async fn covered_until(&self, waba_id: &str, kind: &str) -> Result<Option<i64>, RepoError>;

    /// Applies one poll result atomically: adds `meta_days` to the stored
    /// Meta-Reported Spend, adds `day_adds` to the Estimated Spend counters
    /// (Polling-only WABAs) and advances the watermark to `through`.
    /// `Ok(false)`: the watermark already covered `through` (no writes).
    async fn apply_poll(
        &self,
        workspace_id: &str,
        waba_id: &str,
        kind: &str,
        through: i64,
        meta_days: &[MetaDayAdd],
        day_adds: &[DayAdd],
    ) -> Result<bool, RepoError>;

    /// Stored Meta-Reported Spend rows of a Workspace in `[from, to]`.
    async fn meta_days(
        &self,
        workspace_id: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<MetaReportedDay>, RepoError>;
}

// ---------------------------------------------------------------------------
// BSP Reconciliation (ticket 39).
// ---------------------------------------------------------------------------

/// Stored BSP invoice submissions of a Workspace, children under the
/// Workspace (ADR-0002).
#[async_trait]
pub trait BspInvoiceRepository: Send + Sync {
    async fn add(&self, invoice: &BspInvoice) -> Result<(), RepoError>;

    async fn get(&self, workspace_id: &str, id: &str) -> Result<Option<BspInvoice>, RepoError>;

    /// The newest submission of the Workspace, if any.
    async fn latest(&self, workspace_id: &str) -> Result<Option<BspInvoice>, RepoError>;
}
