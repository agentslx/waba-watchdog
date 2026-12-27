//! Template state as `templates` keeps it: the current state per Template
//! (owner of Template state, Category history and snapshots), its
//! revisions (a snapshot at every change) and the Reclassification flag.
//! Categories are stored normalized (trimmed, upper case: `MARKETING`).

use shared_entities::reclassification::ReclassificationKind;

/// One reading of a Template (a poll, discovery; later a webhook).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedTemplate {
    pub waba_id: String,
    pub template_id: String,
    pub name: String,
    pub language: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// Meta's Category before its last change, when it says.
    pub previous_category: Option<String>,
    /// When Meta applies an announced change, when it says (webhooks).
    pub applies_at: Option<i64>,
    /// Meta's `components` as JSON text; `None` = not part of this reading.
    pub components: Option<String>,
    /// Hex SHA-256 of `components`; empty = content not part of this reading.
    pub content_sha256: String,
    /// Unix seconds.
    pub observed_at: i64,
}

/// The last Applied Reclassification of a Template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedReclassification {
    /// `None`: neither Meta nor our history knew it (never guessed).
    pub from: Option<String>,
    pub to: String,
    pub at: i64,
}

/// What the flagged-templates view shows a Template for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    /// `correct_category` differs from the Category: a change is coming.
    Impending,
    /// Meta already changed the Category.
    Applied,
}

impl Flag {
    pub fn as_str(self) -> &'static str {
        match self {
            Flag::Impending => "impending",
            Flag::Applied => "applied",
        }
    }
}

/// Current state of one Template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateRecord {
    pub waba_id: String,
    pub template_id: String,
    pub name: String,
    pub language: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    /// Only while it differs from `category`.
    pub correct_category: Option<String>,
    pub applies_at: Option<i64>,
    pub components: Option<String>,
    pub content_sha256: String,
    /// Starts at 1; +1 at every change (one revision = one snapshot).
    pub revision: u32,
    pub first_seen_at: i64,
    /// Time of the reading behind the current revision.
    pub observed_at: i64,
    /// Since when the current Impending Reclassification is known.
    pub impending_since: Option<i64>,
    pub applied: Option<AppliedReclassification>,
}

impl TemplateRecord {
    /// Impending wins over an earlier Applied one (it needs action first).
    pub fn flag(&self) -> Option<Flag> {
        if self.correct_category.is_some() {
            Some(Flag::Impending)
        } else if self.applied.is_some() {
            Some(Flag::Applied)
        } else {
            None
        }
    }
}

/// What changed in one revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// First reading of the Template.
    FirstSeen,
    /// The Category changed (Applied Reclassification).
    CategoryApplied,
    /// A (new) `correct_category` differs from the Category.
    Impending,
    /// `correct_category` is gone without a Category change.
    ImpendingCleared,
    StatusChanged,
    ContentChanged,
}

impl Change {
    pub fn as_str(self) -> &'static str {
        match self {
            Change::FirstSeen => "first_seen",
            Change::CategoryApplied => "category_applied",
            Change::Impending => "impending",
            Change::ImpendingCleared => "impending_cleared",
            Change::StatusChanged => "status_changed",
            Change::ContentChanged => "content_changed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "first_seen" => Change::FirstSeen,
            "category_applied" => Change::CategoryApplied,
            "impending" => Change::Impending,
            "impending_cleared" => Change::ImpendingCleared,
            "status_changed" => Change::StatusChanged,
            "content_changed" => Change::ContentChanged,
            _ => return None,
        })
    }
}

/// A Reclassification to announce (`reclassification.detected`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    pub kind: ReclassificationKind,
    pub from: Option<String>,
    pub to: String,
    pub applies_at: Option<i64>,
}

/// One revision: what changed and the snapshot after the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub template_id: String,
    pub revision: u32,
    pub observed_at: i64,
    pub changes: Vec<Change>,
    /// Category before, for a `CategoryApplied` change.
    pub previous_category: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    pub components: Option<String>,
}

/// Result of a reading that changed something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub record: TemplateRecord,
    pub revision: Revision,
    pub signals: Vec<Signal>,
    /// Seen for the first time (signals may predate the connection).
    pub first_seen: bool,
}

/// Meta's Category spelling, normalized; empty = none.
pub fn normalize_category(raw: Option<&str>) -> Option<String> {
    raw.map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty())
}
