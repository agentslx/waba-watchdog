//! Reclassification signals, published by `templates` when it detects an
//! Impending or Applied Reclassification (consumed by `alerts`, ticket 23).
//! Other domains depend on this schema, never on the `templates` crate.

use serde::{Deserialize, Serialize};

use crate::cost_impact::{CostImpact, CostImpactUnknown};

/// Payload schema version of every `reclassification.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::ReclassificationDetected`]. Envelope id =
    /// [`super::ReclassificationDetected::event_id`] (stable: the same
    /// detection published twice has one id; consumers drop the repeat).
    pub const RECLASSIFICATION_DETECTED: &str = "reclassification.detected";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReclassificationKind {
    /// Announced, not yet in effect (`correct_category` differs from the
    /// Category, or Meta's 24h warning).
    Impending,
    /// In effect: the Category changed.
    Applied,
}

impl ReclassificationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Impending => "impending",
            Self::Applied => "applied",
        }
    }
}

/// One detected Reclassification of one Template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReclassificationDetected {
    pub workspace_id: String,
    pub waba_id: String,
    pub template_id: String,
    pub template_name: String,
    pub language: Option<String>,
    pub kind: ReclassificationKind,
    /// Impending: the current Category. Applied: the Category before (Meta's
    /// `previous_category`, else our stored one); `None` when neither is
    /// known (never guessed).
    pub from_category: Option<String>,
    /// Impending: Meta's `correct_category`. Applied: the new Category.
    pub to_category: String,
    /// Impending: when Meta applies it, if it said.
    pub applies_at: Option<i64>,
    /// Unix seconds: when the fact was observed.
    pub detected_at: i64,
    /// Revision of the Template's stored state this detection created
    /// (`templates` history; the Template detail shows it).
    pub revision: u32,
    /// Seen on the first read of the Template (a connect or the first poll),
    /// so it may be older than the connection.
    pub first_seen: bool,
    /// Cost impact (Template volume × price gap) when volume and a Rate Card
    /// gap are known.
    #[serde(default)]
    pub cost_impact: Option<CostImpact>,
    /// Why the cost impact is unknown, when it is: the Template volume, or
    /// the Rate Card gap for the Categories. `None` when the impact is
    /// known (or was never computed: older signals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_impact_unknown: Option<CostImpactUnknown>,
}

impl ReclassificationDetected {
    /// Stable per (Workspace, Template, revision, kind).
    pub fn event_id(&self) -> String {
        format!(
            "reclassification:{}:{}:{}:{}",
            self.workspace_id,
            self.template_id,
            self.revision,
            self.kind.as_str()
        )
    }
}
