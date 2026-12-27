//! Alert: a notice raised for a Workspace when a rule fires. States: open ->
//! acknowledged -> resolved (resolved is final). One Alert per signal; a
//! repeated signal for the same fact joins the active Alert (see
//! [`Alert::dedupe_key`] and `usecases::raise_alert`).

use serde::{Deserialize, Serialize};
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

/// Alert types (rules). Ticket 23 starts with the Reclassification ones;
/// Frequency-Cap, Quality and Budget Alerts add variants here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// Meta announced a Category change (`correct_category` differs, or the
    /// 24h warning).
    ReclassificationImpending,
    /// Meta changed the Category.
    ReclassificationApplied,
}

impl AlertKind {
    pub const ALL: [AlertKind; 2] = [
        AlertKind::ReclassificationImpending,
        AlertKind::ReclassificationApplied,
    ];

    /// Wire and catalog name (`reclassification_impending`, ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReclassificationImpending => "reclassification_impending",
            Self::ReclassificationApplied => "reclassification_applied",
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
}

impl Resolution {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ByUser => "by_user",
            Self::Superseded => "superseded",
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
    /// `None` when the product resolved it ([`Resolution::Superseded`]).
    pub by: Option<Actor>,
    pub at: i64,
    pub reason: Resolution,
    /// The Alert that replaced it (superseded only).
    pub superseded_by: Option<String>,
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
}

impl ReclassificationFacts {
    /// Upper case Category (Meta's spelling), for comparisons.
    pub fn to_is(&self, category: &str) -> bool {
        self.to_category.eq_ignore_ascii_case(category)
    }
}

/// Facts per Alert type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum AlertFacts {
    Reclassification(ReclassificationFacts),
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
            }),
            signal_id: signal_id.to_owned(),
            created_at: now,
            updated_at: now,
            acknowledged: None,
            resolved: None,
            repeats: 0,
        }
    }

    pub fn reclassification(&self) -> &ReclassificationFacts {
        match &self.facts {
            AlertFacts::Reclassification(r) => r,
        }
    }

    /// At most one active Alert per key: a signal whose key has an active
    /// Alert about the same fact joins it. Per Alert type and Template.
    pub fn dedupe_key(&self) -> String {
        match &self.facts {
            AlertFacts::Reclassification(r) => {
                format!("{}:{}", self.kind.as_str(), r.template.template_id)
            }
        }
    }

    /// Same fact as `other` (same key, same target Category): a repeat.
    pub fn same_fact(&self, other: &Alert) -> bool {
        match (&self.facts, &other.facts) {
            (AlertFacts::Reclassification(a), AlertFacts::Reclassification(b)) => {
                self.kind == other.kind
                    && a.template.template_id == b.template.template_id
                    && a.to_category.eq_ignore_ascii_case(&b.to_category)
            }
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
        let r = self.reclassification();
        match (self.kind, r.to_is("MARKETING")) {
            (AlertKind::ReclassificationApplied, true) => Severity::Critical,
            (AlertKind::ReclassificationImpending, true) => Severity::Warning,
            _ => Severity::Info,
        }
    }

    /// Applied: last day to appeal with Meta (detection + 60 days).
    pub fn appeal_until(&self) -> Option<i64> {
        match self.kind {
            AlertKind::ReclassificationApplied => {
                Some(self.reclassification().detected_at + APPEAL_WINDOW_DAYS * DAY)
            }
            AlertKind::ReclassificationImpending => None,
        }
    }

    /// Delivered to Channels? A Reclassification found on the first read of
    /// a Template (connect, first poll) is shown in the app only: the user is
    /// there right then, and a new WABA with many old Reclassifications
    /// would flood their inbox.
    pub fn notifies(&self) -> bool {
        !self.reclassification().first_seen
    }
}
