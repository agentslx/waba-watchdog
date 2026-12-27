//! Plans and Entitlements as other domains see them (schema of the
//! `entitlements.changed` event).
//!
//! The Plan catalog itself (which Plan grants what) lives in `billing`.
//! Exceeding an Entitlement never stops monitoring: consumers may show an
//! upgrade prompt, never block.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Payload schema version of every `entitlements.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::EntitlementsChanged`]: full snapshot, scoped to the
    /// Workspace. Envelope id is stable per change (drop redeliveries by id).
    pub const ENTITLEMENTS_CHANGED: &str = "entitlements.changed";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanId {
    Free,
    Starter,
    Pro,
    Agency,
    Scale,
    Enterprise,
}

impl PlanId {
    pub const ALL: [PlanId; 6] = [
        PlanId::Free,
        PlanId::Starter,
        PlanId::Pro,
        PlanId::Agency,
        PlanId::Scale,
        PlanId::Enterprise,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PlanId::Free => "free",
            PlanId::Starter => "starter",
            PlanId::Pro => "pro",
            PlanId::Agency => "agency",
            PlanId::Scale => "scale",
            PlanId::Enterprise => "enterprise",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == id)
    }
}

impl fmt::Display for PlanId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A numeric Entitlement. JSON: a number, `"unlimited"` or `"custom"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Count(u64),
    Unlimited,
    /// Set per contract (Enterprise).
    Custom,
}

impl Limit {
    /// True when `used` is above a fixed limit. Unlimited/Custom never are.
    pub fn exceeded_by(self, used: u64) -> bool {
        matches!(self, Limit::Count(max) if used > max)
    }
}

impl Serialize for Limit {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Limit::Count(n) => s.serialize_u64(*n),
            Limit::Unlimited => s.serialize_str("unlimited"),
            Limit::Custom => s.serialize_str("custom"),
        }
    }
}

impl<'de> Deserialize<'de> for Limit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Count(u64),
            Word(String),
        }
        match Raw::deserialize(d)? {
            Raw::Count(n) => Ok(Limit::Count(n)),
            Raw::Word(w) if w == "unlimited" => Ok(Limit::Unlimited),
            Raw::Word(w) if w == "custom" => Ok(Limit::Custom),
            Raw::Word(w) => Err(serde::de::Error::custom(format!("unknown limit {w}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub wabas: Limit,
    pub phone_numbers: Limit,
    /// Monitored Estimated Spend per month, USD (a band, not a cap).
    pub monitored_spend_usd: Limit,
    pub history_days: Limit,
    pub llm_lints_per_month: Limit,
    pub members: Limit,
}

/// Feature switches. Ids match the app catalog (`@waba/plans` `FeatureId`,
/// snake_cased).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    ReclassificationAlerts,
    QualityAlerts,
    SpendTracking,
    BudgetAlerts,
    FrequencyCapAlerts,
    Lint,
    LlmLint,
    AllChannels,
    ActionWebhook,
    AppealPack,
    BspReconciliation,
    ClientWorkspaces,
    WhiteLabelReports,
    CustomRules,
    Sso,
    Sla,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entitlements {
    pub limits: Limits,
    pub features: Vec<Feature>,
}

impl Entitlements {
    pub fn has(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }
}

/// Why the Entitlements of a Workspace changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeReason {
    TrialStarted,
    TrialEnded,
    PlanChanged,
    /// An admin set or cleared a Plan/Entitlement override.
    OverrideChanged,
    /// An override reached its expiry.
    OverrideExpired,
}

impl ChangeReason {
    pub const ALL: [ChangeReason; 5] = [
        ChangeReason::TrialStarted,
        ChangeReason::TrialEnded,
        ChangeReason::PlanChanged,
        ChangeReason::OverrideChanged,
        ChangeReason::OverrideExpired,
    ];

    /// Wire and storage form (same as serde).
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeReason::TrialStarted => "trial_started",
            ChangeReason::TrialEnded => "trial_ended",
            ChangeReason::PlanChanged => "plan_changed",
            ChangeReason::OverrideChanged => "override_changed",
            ChangeReason::OverrideExpired => "override_expired",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }
}

/// Payload of `entitlements.changed`: the Workspace's full current state.
/// Consumers keep the latest by `changed_at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementsChanged {
    pub workspace_id: String,
    /// Effective Plan (the trial Plan while a trial runs).
    pub plan: PlanId,
    /// Plan without the trial (Free until a purchase).
    pub base_plan: PlanId,
    /// Unix seconds; set while a trial runs.
    pub trial_ends_at: Option<i64>,
    pub reason: ChangeReason,
    pub entitlements: Entitlements,
    /// Unix seconds when the change took effect.
    pub changed_at: i64,
}
