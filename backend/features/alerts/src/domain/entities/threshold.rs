//! Alert Thresholds: typed settings of the Alert rules (spec "Alerts":
//! "defaults are editable per Workspace and globally in admin").
//!
//! - [`REGISTRY`] lists every entry with its kind and code default. A new
//!   rule adds its entries here (tickets 27 Quality, 32 Budgets 80%/100%,
//!   33 Frequency cap >= 20 per 15 min, 1 h cooldown) plus catalog strings
//!   in the app and admin portal; storage, API and UI need no change.
//! - Effective value ([`resolve`]) = Workspace override > admin default >
//!   code default. A stored value that no longer fits its entry (removed
//!   entry or option, narrowed range, changed kind) is ignored, so the next
//!   level applies.
//! - Alerts read the effective values when they are created; an existing
//!   Alert never changes when a threshold changes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared_entities::budget::{
    DEFAULT_EXCEEDED_PERCENT, DEFAULT_WARNING_PERCENT, EXCEEDED_PERCENT_KEY, MAX_PERCENT,
    MIN_PERCENT, WARNING_PERCENT_KEY,
};
use shared_entities::phone_quality::QualityRating;

use crate::domain::entities::alert::{Alert, AlertFacts, Severity};

/// A stored or effective value. JSON: `true`, `20`, `"warning"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ThresholdValue {
    Bool(bool),
    Int(i64),
    Choice(String),
}

/// Unit of an integer entry (for the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Count,
    Minutes,
    Hours,
    Percent,
}

impl Unit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Percent => "percent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdKind {
    Bool {
        default: bool,
    },
    /// Whole numbers in `min..=max`.
    Int {
        default: i64,
        min: i64,
        max: i64,
        unit: Unit,
    },
    /// One of `options` (exact spelling).
    Choice {
        default: &'static str,
        options: &'static [&'static str],
    },
}

impl ThresholdKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bool { .. } => "bool",
            Self::Int { .. } => "int",
            Self::Choice { .. } => "choice",
        }
    }
}

/// One entry of the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThresholdDef {
    /// Wire, storage and catalog name: `[a-z][a-z0-9_]*`, prefixed by the
    /// rule (`reclassification_min_severity`).
    pub key: &'static str,
    /// The Alert rule it belongs to (UI grouping): `reclassification`, later
    /// `quality`, `budget`, `frequency_cap`.
    pub rule: &'static str,
    pub kind: ThresholdKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ThresholdError {
    #[error("unknown threshold")]
    NotFound,
    /// Wrong type, out of range, or not an option.
    #[error("invalid threshold value")]
    InvalidValue,
}

impl ThresholdDef {
    pub fn code_default(&self) -> ThresholdValue {
        match self.kind {
            ThresholdKind::Bool { default } => ThresholdValue::Bool(default),
            ThresholdKind::Int { default, .. } => ThresholdValue::Int(default),
            ThresholdKind::Choice { default, .. } => ThresholdValue::Choice(default.to_owned()),
        }
    }

    /// `value` if it fits this entry.
    pub fn check(&self, value: &ThresholdValue) -> Result<ThresholdValue, ThresholdError> {
        let fits = match (&self.kind, value) {
            (ThresholdKind::Bool { .. }, ThresholdValue::Bool(_)) => true,
            (ThresholdKind::Int { min, max, .. }, ThresholdValue::Int(v)) => {
                (min..=max).contains(&v)
            }
            (ThresholdKind::Choice { options, .. }, ThresholdValue::Choice(v)) => {
                options.contains(&v.as_str())
            }
            _ => false,
        };
        if fits {
            Ok(value.clone())
        } else {
            Err(ThresholdError::InvalidValue)
        }
    }
}

/// Reclassification Alerts below this severity are shown in the app but
/// not sent to Channels.
pub const RECLASSIFICATION_MIN_SEVERITY: &str = "reclassification_min_severity";
/// Also send Reclassifications found on the first read of a Template
/// (connect, first poll). Off by default: a new WABA with many old
/// Reclassifications would flood the inbox.
pub const RECLASSIFICATION_NOTIFY_FIRST_SEEN: &str = "reclassification_notify_first_seen";

/// Quality Alerts with a rating above this one (`yellow` = every drop,
/// `red` = only drops to RED) are shown in the app but not sent.
pub const QUALITY_MIN_RATING: &str = "quality_min_rating";
/// Also send a low rating found on the first read of a Phone Number
/// (connect, first poll). Off by default, like Reclassifications.
pub const QUALITY_NOTIFY_FIRST_SEEN: &str = "quality_notify_first_seen";

/// Frequency-Cap Failures in one WABA window that open an Alert.
pub const FREQUENCY_CAP_FAILURES: &str = "frequency_cap_failures";
/// Window length of the Frequency-Cap counter (minutes). The counter buckets
/// are fixed 15-minute windows (spec); this setting records the rule.
pub const FREQUENCY_CAP_WINDOW_MINUTES: &str = "frequency_cap_window_minutes";
/// Time after a Frequency-Cap spike Alert during which a new spike is not
/// sent again for the same WABA (minutes).
pub const FREQUENCY_CAP_COOLDOWN_MINUTES: &str = "frequency_cap_cooldown_minutes";

const SEVERITIES: &[&str] = &["info", "warning", "critical"];
const QUALITY_RATINGS: &[&str] = &["yellow", "red"];

/// Every Alert Threshold of the product, in display order.
pub static REGISTRY: &[ThresholdDef] = &[
    ThresholdDef {
        key: RECLASSIFICATION_MIN_SEVERITY,
        rule: "reclassification",
        kind: ThresholdKind::Choice {
            default: "info",
            options: SEVERITIES,
        },
    },
    ThresholdDef {
        key: RECLASSIFICATION_NOTIFY_FIRST_SEEN,
        rule: "reclassification",
        kind: ThresholdKind::Bool { default: false },
    },
    ThresholdDef {
        key: QUALITY_MIN_RATING,
        rule: "quality",
        kind: ThresholdKind::Choice {
            default: "yellow",
            options: QUALITY_RATINGS,
        },
    },
    ThresholdDef {
        key: QUALITY_NOTIFY_FIRST_SEEN,
        rule: "quality",
        kind: ThresholdKind::Bool { default: false },
    },
    ThresholdDef {
        key: WARNING_PERCENT_KEY,
        rule: "budget",
        kind: ThresholdKind::Int {
            default: DEFAULT_WARNING_PERCENT,
            min: MIN_PERCENT,
            max: MAX_PERCENT,
            unit: Unit::Percent,
        },
    },
    ThresholdDef {
        key: EXCEEDED_PERCENT_KEY,
        rule: "budget",
        kind: ThresholdKind::Int {
            default: DEFAULT_EXCEEDED_PERCENT,
            min: MIN_PERCENT,
            max: MAX_PERCENT,
            unit: Unit::Percent,
        },
    },
    ThresholdDef {
        key: FREQUENCY_CAP_FAILURES,
        rule: "frequency_cap",
        kind: ThresholdKind::Int {
            default: 20,
            min: 1,
            max: 10_000,
            unit: Unit::Count,
        },
    },
    ThresholdDef {
        key: FREQUENCY_CAP_WINDOW_MINUTES,
        rule: "frequency_cap",
        kind: ThresholdKind::Int {
            default: 15,
            min: 15,
            max: 15,
            unit: Unit::Minutes,
        },
    },
    ThresholdDef {
        key: FREQUENCY_CAP_COOLDOWN_MINUTES,
        rule: "frequency_cap",
        kind: ThresholdKind::Int {
            default: 60,
            min: 1,
            max: 1_440,
            unit: Unit::Minutes,
        },
    },
];

pub fn find(registry: &'static [ThresholdDef], key: &str) -> Option<&'static ThresholdDef> {
    registry.iter().find(|d| d.key == key)
}

pub fn keys(registry: &[ThresholdDef]) -> Vec<&'static str> {
    registry.iter().map(|d| d.key).collect()
}

/// Unique keys of the form `[a-z][a-z0-9_]{0,63}`; defaults that fit their
/// own entry; non-empty options and ranges.
pub fn check_registry(registry: &[ThresholdDef]) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for d in registry {
        let key_ok = (1..=64).contains(&d.key.len())
            && d.key.starts_with(|c: char| c.is_ascii_lowercase())
            && d.key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !key_ok {
            return Err(format!("bad key {:?}", d.key));
        }
        if !seen.insert(d.key) {
            return Err(format!("duplicate key {}", d.key));
        }
        if d.rule.is_empty() {
            return Err(format!("{}: empty rule", d.key));
        }
        if let ThresholdKind::Int { min, max, .. } = d.kind
            && min > max
        {
            return Err(format!("{}: empty range", d.key));
        }
        if d.check(&d.code_default()).is_err() {
            return Err(format!("{}: default does not fit", d.key));
        }
    }
    Ok(())
}

/// Where an effective value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Code,
    Admin,
    Workspace,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Admin => "admin",
            Self::Workspace => "workspace",
        }
    }
}

/// One entry with its value in effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveThreshold {
    pub def: &'static ThresholdDef,
    /// The admin default if it fits, else `None`.
    pub admin: Option<ThresholdValue>,
    /// The Workspace override if it fits, else `None`.
    pub workspace: Option<ThresholdValue>,
    /// What applies without a Workspace override (admin > code).
    pub default: ThresholdValue,
    pub default_source: Source,
    pub value: ThresholdValue,
    pub source: Source,
}

/// Every entry of a registry, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thresholds(Vec<EffectiveThreshold>);

/// Effective values: Workspace override > admin default > code default.
/// `admin` and `workspace` are the stored values by key (any, unchecked).
pub fn resolve(
    registry: &'static [ThresholdDef],
    admin: &BTreeMap<String, ThresholdValue>,
    workspace: &BTreeMap<String, ThresholdValue>,
) -> Thresholds {
    let fitting = |m: &BTreeMap<String, ThresholdValue>, d: &ThresholdDef| {
        m.get(d.key).and_then(|v| d.check(v).ok())
    };
    Thresholds(
        registry
            .iter()
            .map(|def| {
                let admin = fitting(admin, def);
                let workspace = fitting(workspace, def);
                let (default, default_source) = match &admin {
                    Some(v) => (v.clone(), Source::Admin),
                    None => (def.code_default(), Source::Code),
                };
                let (value, source) = match &workspace {
                    Some(v) => (v.clone(), Source::Workspace),
                    None => (default.clone(), default_source),
                };
                EffectiveThreshold {
                    def,
                    admin,
                    workspace,
                    default,
                    default_source,
                    value,
                    source,
                }
            })
            .collect(),
    )
}

impl Thresholds {
    pub fn items(&self) -> &[EffectiveThreshold] {
        &self.0
    }

    pub fn get(&self, key: &str) -> Option<&EffectiveThreshold> {
        self.0.iter().find(|e| e.def.key == key)
    }

    /// Value of a bool entry (`false` for an unknown key: a programming
    /// error caught by the tests).
    pub fn bool(&self, key: &str) -> bool {
        matches!(
            self.get(key).map(|e| &e.value),
            Some(ThresholdValue::Bool(true))
        )
    }

    /// Value of an int entry (`0` for an unknown key).
    pub fn int(&self, key: &str) -> i64 {
        match self.get(key).map(|e| &e.value) {
            Some(ThresholdValue::Int(v)) => *v,
            _ => 0,
        }
    }

    /// Value of a choice entry (`""` for an unknown key).
    pub fn choice(&self, key: &str) -> &str {
        match self.get(key).map(|e| &e.value) {
            Some(ThresholdValue::Choice(v)) => v,
            _ => "",
        }
    }
}

fn rank(s: Severity) -> u8 {
    match s {
        Severity::Info => 0,
        Severity::Warning => 1,
        Severity::Critical => 2,
    }
}

fn rank_of(name: &str) -> u8 {
    match name {
        "critical" => 2,
        "warning" => 1,
        _ => 0,
    }
}

/// Is this new Reclassification Alert sent to Channels? Not below the
/// minimum severity; not when found on the first read of a Template unless
/// the Workspace asked for those too. The app always shows it.
pub fn reclassification_delivers(alert: &Alert, t: &Thresholds) -> bool {
    let first_seen = matches!(&alert.facts, AlertFacts::Reclassification(r) if r.first_seen);
    if first_seen && !t.bool(RECLASSIFICATION_NOTIFY_FIRST_SEEN) {
        return false;
    }
    rank(alert.severity()) >= rank_of(t.choice(RECLASSIFICATION_MIN_SEVERITY))
}

/// Is this new quality Alert sent to Channels? Not when its rating is
/// above the minimum (`red` = only RED drops); not when found on the first
/// read of a Phone Number unless the Workspace asked for those too.
pub fn quality_delivers(alert: &Alert, t: &Thresholds) -> bool {
    let Some(q) = alert.quality() else {
        return false;
    };
    if q.first_seen && !t.bool(QUALITY_NOTIFY_FIRST_SEEN) {
        return false;
    }
    let min = match t.choice(QUALITY_MIN_RATING) {
        "red" => QualityRating::Red,
        _ => QualityRating::Yellow,
    };
    // `rank`: RED 0 < YELLOW 1 < GREEN 2; lower is worse.
    q.to_rating.rank() <= min.rank()
}

/// Is this new Alert sent to Channels, given the Workspace's thresholds?
/// One arm per Alert type.
pub fn delivers(alert: &Alert, t: &Thresholds) -> bool {
    match &alert.facts {
        AlertFacts::Reclassification(_) => reclassification_delivers(alert, t),
        AlertFacts::Quality(_) => quality_delivers(alert, t),
        // Budget thresholds are the firing percentages themselves, not a
        // delivery filter: every reached Budget Alert is delivered.
        AlertFacts::Budget(_) => true,
        // The threshold and cooldown were checked when the Alert was created.
        AlertFacts::FrequencyCap(f) => f.count >= t.int(FREQUENCY_CAP_FAILURES),
    }
}
