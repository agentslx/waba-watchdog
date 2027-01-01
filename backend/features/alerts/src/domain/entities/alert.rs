//! Alert: a notice raised for a Workspace when a rule fires. States: open ->
//! acknowledged -> resolved (resolved is final). One Alert per signal; a
//! repeated signal for the same fact joins the active Alert (see
//! [`Alert::dedupe_key`] and `usecases::raise_alert`).

use serde::{Deserialize, Serialize};
use shared_entities::budget::{BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};
use shared_entities::cost_impact::{CostImpact, CostImpactUnknown};
use shared_entities::frequency_cap::FrequencyCapCounted;
use shared_entities::phone_quality::{PhoneQualityChanged, QualityRating};
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

/// Alert types (rules). Ticket 23 starts with the Reclassification ones;
/// Frequency-Cap and Budget Alerts add variants here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// Meta announced a Category change (`correct_category` differs, or the
    /// 24h warning).
    ReclassificationImpending,
    /// Meta changed the Category.
    ReclassificationApplied,
    /// A Phone Number's Quality Rating went down (ticket 27). Resolves
    /// itself when the rating recovers.
    QualityDowngrade,
    /// A daily Budget reached its lower threshold (default 80%).
    BudgetWarning,
    /// A daily Budget reached its limit threshold (default 100%).
    BudgetExceeded,
    /// Frequency-Cap Failures spiked in a WABA's window (ticket 33).
    FrequencyCap,
}

impl AlertKind {
    pub const ALL: [AlertKind; 6] = [
        AlertKind::ReclassificationImpending,
        AlertKind::ReclassificationApplied,
        AlertKind::QualityDowngrade,
        AlertKind::BudgetWarning,
        AlertKind::BudgetExceeded,
        AlertKind::FrequencyCap,
    ];

    /// Wire and catalog name (`reclassification_impending`, ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReclassificationImpending => "reclassification_impending",
            Self::ReclassificationApplied => "reclassification_applied",
            Self::QualityDowngrade => "quality_downgrade",
            Self::BudgetWarning => "budget_warning",
            Self::BudgetExceeded => "budget_exceeded",
            Self::FrequencyCap => "frequency_cap",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertState {
    Open,
    Acknowledged,
    Resolved,
}

impl AlertState {
    pub const ALL: [AlertState; 3] = [
        AlertState::Open,
        AlertState::Acknowledged,
        AlertState::Resolved,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Acknowledged => "acknowledged",
            Self::Resolved => "resolved",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Open or acknowledged: still needs someone.
    pub fn is_active(self) -> bool {
        self != Self::Resolved
    }
}

/// How urgent. Drives the Channel color and the badge; the words are in
/// the texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

/// A signed-in user who changed an Alert ("who handled what").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub user_id: String,
    pub email: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// A Member resolved it.
    ByUser,
    /// A newer Alert about the same Template replaced it (e.g. the
    /// Impending Reclassification was Applied).
    Superseded,
    /// The product resolved it: the fact behind it is gone (the Quality
    /// Rating is back where the drop started).
    Recovered,
}

impl Resolution {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ByUser => "by_user",
            Self::Superseded => "superseded",
            Self::Recovered => "recovered",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acknowledged {
    pub by: Actor,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    /// `None` when the product resolved it ([`Resolution::Superseded`],
    /// [`Resolution::Recovered`]).
    pub by: Option<Actor>,
    pub at: i64,
    pub reason: Resolution,
    /// The Alert that replaced it (superseded only).
    pub superseded_by: Option<String>,
    /// The Quality Rating it recovered to (recovered only).
    #[serde(default)]
    pub recovered_to: Option<QualityRating>,
}

/// The Template a Reclassification Alert is about. Ids are Meta's strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRef {
    pub waba_id: String,
    pub template_id: String,
    pub name: String,
    pub language: Option<String>,
}

/// What `templates` detected (`reclassification.detected`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclassificationFacts {
    pub template: TemplateRef,
    /// `None`: Meta did not say and it was not seen before (never guessed).
    pub from_category: Option<String>,
    pub to_category: String,
    /// Impending: when Meta applies it, if it said.
    pub applies_at: Option<i64>,
    pub detected_at: i64,
    /// Revision of the Template's history (Template detail).
    pub revision: u32,
    /// Found on the first read of the Template (connect / first poll).
    pub first_seen: bool,
    /// Cost impact (Template volume × price gap) when known at detection.
    #[serde(default)]
    pub cost_impact: Option<CostImpact>,
    /// Why the cost impact is unknown, when it is: the Template volume, or
    /// the Rate Card gap for the Categories. `None` when the impact is
    /// known (or from Alerts saved before the reason was recorded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_impact_unknown: Option<CostImpactUnknown>,
}

impl ReclassificationFacts {
    /// Upper case Category (Meta's spelling), for comparisons.
    pub fn to_is(&self, category: &str) -> bool {
        self.to_category.eq_ignore_ascii_case(category)
    }
}

/// The Phone Number a quality Alert is about. Ids are Meta's strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneRef {
    pub waba_id: String,
    pub phone_number_id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
}

/// What `ingest` saw (`phone_quality.changed`, downgrade).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityFacts {
    pub phone: PhoneRef,
    /// Where the drop started (the last known rating before the first
    /// downgrade of this Alert); `None` = not known (first reading). The
    /// Alert resolves once the rating is back here (`None`: GREEN).
    pub from_rating: Option<QualityRating>,
    pub to_rating: QualityRating,
    pub detected_at: i64,
    /// Revision of the Phone Number's quality state in `ingest`.
    pub revision: u32,
    /// Found on the first reading of the number (connect / first poll).
    pub first_seen: bool,
}

impl QualityFacts {
    /// The rating that ends the Alert.
    pub fn recovers_at(&self) -> QualityRating {
        self.from_rating.unwrap_or(QualityRating::Green)
    }
}

/// What `spend` evaluated when a daily Budget threshold was reached
/// (ticket 32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetFacts {
    pub scope: BudgetScope,
    /// Set for `scope = waba`.
    pub waba_id: Option<String>,
    /// Workspace-local Budget day (`YYYY-MM-DD`).
    pub local_date: String,
    pub threshold: BudgetThresholdLevel,
    /// Effective threshold percentage in effect when the Alert opened.
    pub threshold_percent: i64,
    pub budget_currency: String,
    pub budget_micros: i64,
    pub spent_micros: i64,
    /// True when a spend row had no FX rate and was evaluated unconverted.
    pub conversion_missing: bool,
    pub detected_at: i64,
}

/// What `spend` counted for a WABA's Frequency-Cap Failure window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyCapFacts {
    pub waba_id: String,
    /// Failures in this WABA and window when the Alert opened.
    pub count: i64,
    /// Start of the fixed 15-minute window (Unix seconds).
    pub window_start: i64,
    pub window_minutes: u32,
    pub detected_at: i64,
}

/// Facts per Alert type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum AlertFacts {
    Reclassification(ReclassificationFacts),
    Quality(QualityFacts),
    Budget(BudgetFacts),
    FrequencyCap(FrequencyCapFacts),
}

/// Meta's appeal window for a Reclassification (days after it applied).
pub const APPEAL_WINDOW_DAYS: i64 = 60;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    /// Ours, sorts by creation time (newest first = reverse order).
    pub id: String,
    pub workspace_id: String,
    pub kind: AlertKind,
    pub state: AlertState,
    pub facts: AlertFacts,
    /// Event id of the signal that opened it.
    pub signal_id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub acknowledged: Option<Acknowledged>,
    pub resolved: Option<Resolved>,
    /// Later signals about the same fact (joined, not a new Alert).
    pub repeats: u32,
    /// Version of the operator's Playbook texts current when it opened
    /// (`None`: built-in texts; also Alerts from before ticket 40).
    #[serde(default)]
    pub playbook_version: Option<u32>,
}

/// The id: creation time (10 digits, so ids sort by time) + a digest of
/// the signal id (unique per signal). The digest comes from the caller.
pub fn alert_id(created_at: i64, signal_digest: &str) -> String {
    let short: String = signal_digest.chars().take(16).collect();
    format!("{:010}{short}", created_at.max(0))
}

impl Alert {
    /// Builds the open Alert for one Reclassification signal.
    pub fn from_reclassification(
        id: String,
        signal_id: &str,
        s: &ReclassificationDetected,
        now: i64,
    ) -> Alert {
        let kind = match s.kind {
            ReclassificationKind::Impending => AlertKind::ReclassificationImpending,
            ReclassificationKind::Applied => AlertKind::ReclassificationApplied,
        };
        Alert {
            id,
            workspace_id: s.workspace_id.clone(),
            kind,
            state: AlertState::Open,
            facts: AlertFacts::Reclassification(ReclassificationFacts {
                template: TemplateRef {
                    waba_id: s.waba_id.clone(),
                    template_id: s.template_id.clone(),
                    name: s.template_name.clone(),
                    language: s.language.clone(),
                },
                from_category: s.from_category.clone(),
                to_category: s.to_category.clone(),
                applies_at: s.applies_at,
                detected_at: s.detected_at,
                revision: s.revision,
                first_seen: s.first_seen,
                cost_impact: s.cost_impact.clone(),
                cost_impact_unknown: s.cost_impact_unknown,
            }),
            signal_id: signal_id.to_owned(),
            created_at: now,
            updated_at: now,
            acknowledged: None,
            resolved: None,
            repeats: 0,
            playbook_version: None,
        }
    }

    pub fn reclassification(&self) -> Option<&ReclassificationFacts> {
        match &self.facts {
            AlertFacts::Reclassification(r) => Some(r),
            AlertFacts::Quality(_) | AlertFacts::Budget(_) | AlertFacts::FrequencyCap(_) => None,
        }
    }

    pub fn quality(&self) -> Option<&QualityFacts> {
        match &self.facts {
            AlertFacts::Quality(q) => Some(q),
            AlertFacts::Reclassification(_)
            | AlertFacts::Budget(_)
            | AlertFacts::FrequencyCap(_) => None,
        }
    }

    pub fn budget(&self) -> Option<&BudgetFacts> {
        match &self.facts {
            AlertFacts::Budget(b) => Some(b),
            AlertFacts::Reclassification(_)
            | AlertFacts::Quality(_)
            | AlertFacts::FrequencyCap(_) => None,
        }
    }

    pub fn frequency_cap(&self) -> Option<&FrequencyCapFacts> {
        match &self.facts {
            AlertFacts::FrequencyCap(f) => Some(f),
            AlertFacts::Reclassification(_) | AlertFacts::Quality(_) | AlertFacts::Budget(_) => {
                None
            }
        }
    }

    /// Builds the open Budget Alert for one threshold signal.
    pub fn from_budget(id: String, signal_id: &str, s: &BudgetThresholdReached, now: i64) -> Alert {
        Alert {
            id,
            workspace_id: s.workspace_id.clone(),
            kind: match s.threshold {
                BudgetThresholdLevel::Warning => AlertKind::BudgetWarning,
                BudgetThresholdLevel::Exceeded => AlertKind::BudgetExceeded,
            },
            state: AlertState::Open,
            facts: AlertFacts::Budget(BudgetFacts {
                scope: s.scope,
                waba_id: s.waba_id.clone(),
                local_date: s.local_date.clone(),
                threshold: s.threshold,
                threshold_percent: s.threshold_percent,
                budget_currency: s.budget_currency.clone(),
                budget_micros: s.budget_micros,
                spent_micros: s.spent_micros,
                conversion_missing: s.conversion_missing,
                detected_at: s.detected_at,
            }),
            signal_id: signal_id.to_owned(),
            created_at: now,
            updated_at: now,
            acknowledged: None,
            resolved: None,
            repeats: 0,
            playbook_version: None,
        }
    }

    /// Builds the open quality Alert for one downgrade. `from_rating` is
    /// where the drop started (the caller keeps the one of an Alert it
    /// supersedes).
    pub fn from_quality(
        id: String,
        signal_id: &str,
        s: &PhoneQualityChanged,
        from_rating: Option<QualityRating>,
        now: i64,
    ) -> Alert {
        Alert {
            id,
            workspace_id: s.workspace_id.clone(),
            kind: AlertKind::QualityDowngrade,
            state: AlertState::Open,
            facts: AlertFacts::Quality(QualityFacts {
                phone: PhoneRef {
                    waba_id: s.waba_id.clone(),
                    phone_number_id: s.phone_number_id.clone(),
                    display_phone_number: s.display_phone_number.clone(),
                    verified_name: s.verified_name.clone(),
                },
                from_rating,
                to_rating: s.to_rating,
                detected_at: s.detected_at,
                revision: s.revision,
                first_seen: s.first_seen,
            }),
            signal_id: signal_id.to_owned(),
            created_at: now,
            updated_at: now,
            acknowledged: None,
            resolved: None,
            repeats: 0,
            playbook_version: None,
        }
    }

    /// Builds the open Frequency-Cap spike Alert for one counted failure.
    pub fn from_frequency_cap(
        id: String,
        signal_id: &str,
        s: &FrequencyCapCounted,
        now: i64,
    ) -> Alert {
        Alert {
            id,
            workspace_id: s.workspace_id.clone(),
            kind: AlertKind::FrequencyCap,
            state: AlertState::Open,
            facts: AlertFacts::FrequencyCap(FrequencyCapFacts {
                waba_id: s.waba_id.clone(),
                count: s.count,
                window_start: s.window_start,
                window_minutes: s.window_minutes,
                detected_at: s.occurred_at,
            }),
            signal_id: signal_id.to_owned(),
            created_at: now,
            updated_at: now,
            acknowledged: None,
            resolved: None,
            repeats: 0,
            playbook_version: None,
        }
    }

    /// At most one active Alert per key: a signal whose key has an active
    /// Alert about the same fact joins it. Per Alert type and Template /
    /// Phone Number; a Frequency-Cap spike per WABA and window.
    pub fn dedupe_key(&self) -> String {
        match &self.facts {
            AlertFacts::Reclassification(r) => {
                format!("{}:{}", self.kind.as_str(), r.template.template_id)
            }
            AlertFacts::Quality(q) => quality_key(&q.phone.phone_number_id),
            AlertFacts::Budget(b) => format!(
                "{}:{}:{}:{}",
                self.kind.as_str(),
                b.scope.as_str(),
                b.waba_id.as_deref().unwrap_or("-"),
                b.local_date
            ),
            AlertFacts::FrequencyCap(f) => frequency_cap_key(&f.waba_id, f.window_start),
        }
    }

    /// Same fact as `other` (same key, same target Category or rating): a
    /// repeat.
    pub fn same_fact(&self, other: &Alert) -> bool {
        match (&self.facts, &other.facts) {
            (AlertFacts::Reclassification(a), AlertFacts::Reclassification(b)) => {
                self.kind == other.kind
                    && a.template.template_id == b.template.template_id
                    && a.to_category.eq_ignore_ascii_case(&b.to_category)
            }
            (AlertFacts::Quality(a), AlertFacts::Quality(b)) => {
                a.phone.phone_number_id == b.phone.phone_number_id && a.to_rating == b.to_rating
            }
            (AlertFacts::Budget(a), AlertFacts::Budget(b)) => {
                self.kind == other.kind
                    && a.scope == b.scope
                    && a.waba_id == b.waba_id
                    && a.local_date == b.local_date
                    && a.threshold == b.threshold
            }
            (AlertFacts::FrequencyCap(a), AlertFacts::FrequencyCap(b)) => {
                a.waba_id == b.waba_id && a.window_start == b.window_start
            }
            _ => false,
        }
    }

    /// Keys of active Alerts this one replaces when it opens: an Applied
    /// Reclassification ends the Impending one of the same Template.
    pub fn supersedes_keys(&self) -> Vec<String> {
        match (&self.facts, self.kind) {
            (AlertFacts::Reclassification(r), AlertKind::ReclassificationApplied) => vec![format!(
                "{}:{}",
                AlertKind::ReclassificationImpending.as_str(),
                r.template.template_id
            )],
            _ => vec![],
        }
    }

    pub fn severity(&self) -> Severity {
        match &self.facts {
            AlertFacts::Reclassification(r) => match (self.kind, r.to_is("MARKETING")) {
                (AlertKind::ReclassificationApplied, true) => Severity::Critical,
                (AlertKind::ReclassificationImpending, true) => Severity::Warning,
                _ => Severity::Info,
            },
            AlertFacts::Quality(q) => match q.to_rating {
                QualityRating::Red => Severity::Critical,
                QualityRating::Yellow => Severity::Warning,
                QualityRating::Green => Severity::Info,
            },
            AlertFacts::Budget(b) => match b.threshold {
                BudgetThresholdLevel::Warning => Severity::Warning,
                BudgetThresholdLevel::Exceeded => Severity::Critical,
            },
            AlertFacts::FrequencyCap(_) => Severity::Warning,
        }
    }

    /// Applied: last day to appeal with Meta (detection + 60 days).
    pub fn appeal_until(&self) -> Option<i64> {
        match (self.kind, self.reclassification()) {
            (AlertKind::ReclassificationApplied, Some(r)) => {
                Some(r.detected_at + APPEAL_WINDOW_DAYS * DAY)
            }
            _ => None,
        }
    }

    /// Found on the first read of its Template or Phone Number.
    pub fn first_seen(&self) -> bool {
        match &self.facts {
            AlertFacts::Reclassification(r) => r.first_seen,
            AlertFacts::Quality(q) => q.first_seen,
            AlertFacts::Budget(_) | AlertFacts::FrequencyCap(_) => false,
        }
    }
}

/// Active key of the quality Alert of one Phone Number.
pub fn quality_key(phone_number_id: &str) -> String {
    format!(
        "{}:{}",
        AlertKind::QualityDowngrade.as_str(),
        phone_number_id
    )
}

/// Active key of the Frequency-Cap spike Alert of one WABA and window.
pub fn frequency_cap_key(waba_id: &str, window_start: i64) -> String {
    format!(
        "{}:{}:{}",
        AlertKind::FrequencyCap.as_str(),
        waba_id,
        window_start
    )
}

/// What a quality signal does to the Phone Number's active quality Alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityDecision {
    /// Open a new Alert (it supersedes the active one, if any) with this
    /// start of the drop.
    Open { from_rating: Option<QualityRating> },
    /// Same rating as the active Alert: a repeat.
    Join,
    /// The rating is back where the drop started: resolve (`recovered`).
    Resolve,
    /// Nothing to do: a recovery with no active Alert, or only part of the
    /// way back (the Alert stays until the rating is back).
    Ignore,
}

/// The quality rule (spec: an Alert on any downgrade; it resolves itself
/// when the rating recovers).
pub fn quality_decision(active: Option<&QualityFacts>, s: &PhoneQualityChanged) -> QualityDecision {
    use shared_entities::phone_quality::QualityChangeKind::{Downgrade, Recovery};
    match (s.kind, active) {
        (Downgrade, None) => QualityDecision::Open {
            from_rating: s.from_rating,
        },
        (Downgrade, Some(a)) if a.to_rating == s.to_rating => QualityDecision::Join,
        // A further drop (or a new one after a missed recovery): escalate,
        // keeping where the drop started.
        (Downgrade, Some(a)) => QualityDecision::Open {
            from_rating: a.from_rating,
        },
        (Recovery, Some(a)) if s.to_rating.rank() >= a.recovers_at().rank() => {
            QualityDecision::Resolve
        }
        (Recovery, _) => QualityDecision::Ignore,
    }
}
