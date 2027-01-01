//! Ports the use cases need; impls in `data`.

use async_trait::async_trait;

use crate::domain::entities::fx::FxRate;
use crate::domain::entities::message_billing::MessageBilling;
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

/// The caller's Workspace and its settings (owned by `workspace`).
#[async_trait]
pub trait WorkspaceInfo: Send + Sync {
    async fn settings_of(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceSettingsInfo>, RepoError>;

    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, RepoError>;
}
