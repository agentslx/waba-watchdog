//! Appeal Pack (CONTEXT.md): the evidence a user files with Meta within 60
//! days of an Applied Reclassification. Assembled from stored history
//! (`usecases::appeal_pack`), rendered printable by the app. Advisory only:
//! the product never files anything with Meta (there is no API for it).

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::{Entitlements, Feature};

use crate::domain::entities::lint::{LintLanguage, LintReport, TemplateDraft};
use crate::domain::entities::review::{ReviewFailure, ReviewStatus};
use crate::domain::entities::template_state::{Change, Revision, TemplateRecord};

/// Meta's appeal window after a Reclassification (60 days).
pub const APPEAL_WINDOW_SECS: i64 = 60 * 86_400;

/// The Applied Reclassification a pack is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackReclassification {
    /// The revision that recorded the Category change.
    pub revision: u32,
    /// `None`: neither Meta nor our history knew it.
    pub from: Option<String>,
    pub to: String,
    /// When we detected it (reading time; Unix seconds).
    pub at: i64,
    /// Last moment to appeal: `at` + 60 days.
    pub deadline: i64,
}

/// Days left to appeal, at `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Countdown {
    /// Whole days left, rounded up (0 once the deadline passed).
    pub days_left: i64,
    pub expired: bool,
}

/// One step of the Category history (first reading, Category change,
/// Reclassification announced or withdrawn), oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryStep {
    pub revision: u32,
    pub at: i64,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// Category before, for a Category change.
    pub previous_category: Option<String>,
    pub changes: Vec<Change>,
}

/// A category state Observation: what Meta said about the Template's
/// Category at one time (first time we saw that pair).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationFact {
    pub category: Option<String>,
    pub correct_category: Option<String>,
    pub observed_at: i64,
}

/// The Lint of the content Meta reclassified: no finding is evidence that
/// the wording is Utility; findings say what to fix first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtilityEvidence {
    pub language: LintLanguage,
    /// The text that was linted (from the snapshot before, else after).
    pub draft: TemplateDraft,
    pub report: LintReport,
}

/// Why there is no [`UtilityEvidence`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoEvidence {
    /// No snapshot with text content.
    NoContent,
    /// Lint has no rules for the Template's language.
    LanguageUnsupported,
}

impl NoEvidence {
    pub fn as_str(self) -> &'static str {
        match self {
            NoEvidence::NoContent => "no_content",
            NoEvidence::LanguageUnsupported => "language_unsupported",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppealPack {
    /// Current state of the Template.
    pub template: TemplateRecord,
    pub reclassification: PackReclassification,
    pub countdown: Countdown,
    /// Snapshot before the change (`None`: the change came with the first
    /// reading, Meta told us the earlier Category).
    pub before: Option<Revision>,
    /// Snapshot recorded with the change.
    pub after: Revision,
    /// `Some(true)`: the content did not change with the Category.
    pub content_unchanged: Option<bool>,
    pub category_history: Vec<CategoryStep>,
    /// Every revision, oldest first.
    pub timeline: Vec<Revision>,
    /// Category state Observations, oldest first.
    pub observations: Vec<ObservationFact>,
    pub evidence: Result<UtilityEvidence, NoEvidence>,
    /// English appeal text with `[...]` blanks the user fills in.
    pub appeal_text: String,
}

/// One LLM-drafted appeal text for one Reclassification (async job).
/// Counted against the monthly AI Lint Entitlement (`llm_lints_per_month`,
/// the Plan's LLM budget) when started; a failed draft gives it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppealDraft {
    /// Opaque id of this attempt (UUID); a new draft replaces the old one.
    pub id: String,
    pub workspace_id: String,
    pub template_id: String,
    /// The Reclassification's revision.
    pub revision: u32,
    pub status: ReviewStatus,
    /// Unix seconds.
    pub created_at: i64,
    /// `YYYY-MM` the draft was counted in (a refund goes there too).
    pub period: String,
    /// `done`: the drafted text (English).
    pub text: Option<String>,
    pub failure: Option<ReviewFailure>,
}

/// A draft not done by then counts as timed out (seconds after start).
pub const DRAFT_DEADLINE_SECS: i64 = 120;

impl AppealDraft {
    pub fn overdue(&self, now: i64) -> bool {
        !self.status.finished() && now > self.created_at + DRAFT_DEADLINE_SECS
    }
}

/// The Plan has the Appeal Pack (Pro and up). No Entitlements copy yet =
/// Free, which has none.
pub fn appeal_pack_in_plan(entitlements: Option<&Entitlements>) -> bool {
    entitlements.is_some_and(|e| e.has(Feature::AppealPack))
}

/// `YYYY-MM-DD` (UTC) of a Unix time.
pub fn date_of(unix: i64) -> String {
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
