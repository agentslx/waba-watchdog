//! Budget threshold signals, published by `spend` when a Workspace's or
//! WABA's daily Estimated Spend reaches an Alert threshold, and consumed by
//! `alerts` (ticket 32). Other domains depend on this schema, never on the
//! `spend` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `budget.*` event type.
pub const VERSION: u32 = 1;

/// Alert Threshold keys of the Budget rules (ticket 40 registry, in
/// `alerts`). `spend` reads the effective percentages when it evaluates.
pub const WARNING_PERCENT_KEY: &str = "budget_warning_percent";
pub const EXCEEDED_PERCENT_KEY: &str = "budget_exceeded_percent";
/// Product defaults (80% and 100% of the daily Budget).
pub const DEFAULT_WARNING_PERCENT: i64 = 80;
pub const DEFAULT_EXCEEDED_PERCENT: i64 = 100;
/// Valid range of a Budget percentage threshold.
pub const MIN_PERCENT: i64 = 1;
pub const MAX_PERCENT: i64 = 100;

pub mod event_types {
    /// Payload [`super::BudgetThresholdReached`]. Envelope id =
    /// [`super::BudgetThresholdReached::event_id`].
    pub const BUDGET_THRESHOLD_REACHED: &str = "budget.threshold_reached";
}

/// Which Budget was evaluated: the Workspace's daily Budget (a cap on the
/// total Workspace spend), or one WABA's own daily Budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScope {
    Workspace,
    Waba,
}

impl BudgetScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Waba => "waba",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "workspace" => Some(Self::Workspace),
            "waba" => Some(Self::Waba),
            _ => None,
        }
    }
}

/// Which Budget threshold was reached. Each fires at most once per local
/// day and scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetThresholdLevel {
    /// The lower (default 80%) warning threshold.
    Warning,
    /// The higher (default 100%) Budget limit threshold.
    Exceeded,
}

impl BudgetThresholdLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Exceeded => "exceeded",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "warning" => Some(Self::Warning),
            "exceeded" => Some(Self::Exceeded),
            _ => None,
        }
    }
}

/// One daily Budget threshold reached. Money is in micros of the Workspace
/// Currency (`budget_currency`). `conversion_missing` is true when at least
/// one spend row had no FX rate and was evaluated in its original currency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetThresholdReached {
    pub workspace_id: String,
    /// Workspace-local date (`YYYY-MM-DD`) of the Budget day.
    pub local_date: String,
    pub scope: BudgetScope,
    /// Set for `scope = waba`.
    pub waba_id: Option<String>,
    pub threshold: BudgetThresholdLevel,
    /// Effective percentage threshold in effect when the Alert opened.
    pub threshold_percent: i64,
    pub budget_currency: String,
    pub budget_micros: i64,
    pub spent_micros: i64,
    pub conversion_missing: bool,
    /// Unix seconds when the threshold was reached.
    pub detected_at: i64,
}

impl BudgetThresholdReached {
    /// Stable per (Workspace, scope, local day, threshold level): a
    /// redelivery of the same fact has the same id.
    pub fn event_id(&self) -> String {
        format!(
            "budget:{}:{}:{}:{}:{}",
            self.workspace_id,
            self.scope.as_str(),
            self.waba_id.as_deref().unwrap_or("-"),
            self.local_date,
            self.threshold.as_str()
        )
    }
}
