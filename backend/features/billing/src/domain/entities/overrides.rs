//! Admin overrides of a Workspace's Plan or single Entitlements. Applied on
//! top of the Plan's Entitlements: a Plan override replaces the effective
//! Plan (also during a trial); limit and feature overrides then replace
//! single values. Each override carries a reason, who set it and an
//! optional expiry; an expired override no longer applies (computed on
//! read, the expiry job only records and announces it).

use serde_json::{Value, json};
use shared_entities::entitlements::{Entitlements, Feature, Limit, Limits, PlanId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LimitName {
    Projects,
    Integrations,
    MeteredUsageUsd,
    HistoryDays,
    AiCreditsPerMonth,
    Members,
}

impl LimitName {
    pub const ALL: [LimitName; 6] = [
        LimitName::Projects,
        LimitName::Integrations,
        LimitName::MeteredUsageUsd,
        LimitName::HistoryDays,
        LimitName::AiCreditsPerMonth,
        LimitName::Members,
    ];

    /// Same names as the `limits` JSON fields.
    pub fn as_str(self) -> &'static str {
        match self {
            LimitName::Projects => "projects",
            LimitName::Integrations => "integrations",
            LimitName::MeteredUsageUsd => "metered_usage_usd",
            LimitName::HistoryDays => "history_days",
            LimitName::AiCreditsPerMonth => "ai_credits_per_month",
            LimitName::Members => "members",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.as_str() == s)
    }

    fn slot(self, limits: &mut Limits) -> &mut Limit {
        match self {
            LimitName::Projects => &mut limits.projects,
            LimitName::Integrations => &mut limits.integrations,
            LimitName::MeteredUsageUsd => &mut limits.metered_usage_usd,
            LimitName::HistoryDays => &mut limits.history_days,
            LimitName::AiCreditsPerMonth => &mut limits.ai_credits_per_month,
            LimitName::Members => &mut limits.members,
        }
    }
}

fn feature_id(f: Feature) -> String {
    match serde_json::to_value(f) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}

/// What an override replaces. Text form: `plan`, `limit.<name>`,
/// `feature.<id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverrideTarget {
    Plan,
    Limit(LimitName),
    Feature(Feature),
}

impl OverrideTarget {
    pub fn parse(s: &str) -> Option<Self> {
        if s == "plan" {
            return Some(OverrideTarget::Plan);
        }
        if let Some(l) = s.strip_prefix("limit.") {
            return LimitName::parse(l).map(OverrideTarget::Limit);
        }
        let f = s.strip_prefix("feature.")?;
        serde_json::from_value(Value::String(f.to_owned()))
            .ok()
            .map(OverrideTarget::Feature)
    }

    pub fn as_string(&self) -> String {
        match self {
            OverrideTarget::Plan => "plan".to_owned(),
            OverrideTarget::Limit(l) => format!("limit.{}", l.as_str()),
            OverrideTarget::Feature(f) => format!("feature.{}", feature_id(*f)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverrideValue {
    Plan(PlanId),
    Limit(Limit),
    Feature(bool),
}

impl OverrideValue {
    /// The value for `target` from its JSON form (Plan id, limit number or
    /// `"unlimited"`/`"custom"`, feature boolean). `None` when it does not fit.
    pub fn parse(target: OverrideTarget, v: &Value) -> Option<Self> {
        match target {
            OverrideTarget::Plan => v.as_str().and_then(PlanId::parse).map(OverrideValue::Plan),
            OverrideTarget::Limit(_) => serde_json::from_value::<Limit>(v.clone())
                .ok()
                .map(OverrideValue::Limit),
            OverrideTarget::Feature(_) => v.as_bool().map(OverrideValue::Feature),
        }
    }

    pub fn to_json(self) -> Value {
        match self {
            OverrideValue::Plan(p) => json!(p.as_str()),
            OverrideValue::Limit(l) => serde_json::to_value(l).unwrap_or(Value::Null),
            OverrideValue::Feature(b) => json!(b),
        }
    }
}

/// The admin who set an override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admin {
    pub id: String,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub target: OverrideTarget,
    pub value: OverrideValue,
    pub reason: String,
    pub set_by: Admin,
    /// Unix seconds.
    pub set_at: i64,
    pub expires_at: Option<i64>,
}

impl Override {
    pub fn active(&self, now: i64) -> bool {
        self.expires_at.is_none_or(|e| e > now)
    }

    /// `{value, expires_at}`: the audited form.
    pub fn audit_json(&self) -> Value {
        json!({"value": self.value.to_json(), "expires_at": self.expires_at})
    }
}

/// The Plan override active at `now`, if any.
pub fn plan_override(overrides: &[Override], now: i64) -> Option<PlanId> {
    overrides
        .iter()
        .filter(|o| o.active(now))
        .find_map(|o| match o.value {
            OverrideValue::Plan(p) => Some(p),
            _ => None,
        })
}

/// Applies the limit and feature overrides active at `now`.
pub fn apply(mut e: Entitlements, overrides: &[Override], now: i64) -> Entitlements {
    for o in overrides.iter().filter(|o| o.active(now)) {
        match (o.target, o.value) {
            (OverrideTarget::Limit(name), OverrideValue::Limit(v)) => *name.slot(&mut e.limits) = v,
            (OverrideTarget::Feature(f), OverrideValue::Feature(on)) => {
                e.features.retain(|x| *x != f);
                if on {
                    e.features.push(f);
                }
            }
            _ => {}
        }
    }
    e
}
