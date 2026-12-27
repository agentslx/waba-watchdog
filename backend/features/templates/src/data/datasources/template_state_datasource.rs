//! Template state tables (ticket 22). `templates` is the one owner of
//! Template state; `ingest` only publishes readings. All keyed under the
//! Workspace, so a WABA that moves to another Workspace never shows its
//! old history there.
//!
//! - `template_state`: current state, key `<workspace id>` / `<template
//!   id>` (all Templates of a Workspace = one partition query). Sparse
//!   index `flagged_templates`: only Templates with a flag (flagged view).
//! - `template_revision`: one snapshot per change, key `<workspace id>` /
//!   `<template id>#<revision, 10 digits>` (a Template's history = one
//!   prefix query). Kept (no TTL).
//! - `template_observation`: category state Observations, key
//!   `<workspace id>` / `<template id>|<category>|<correct_category>`,
//!   put-if-absent (first writer wins). Kept.

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

pub const FLAGGED_TEMPLATES: Index = Index::new("flagged_templates");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateStateRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub template_id: String,
    pub name: String,
    pub language: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    pub applies_at: Option<i64>,
    pub components: Option<String>,
    pub content_sha256: String,
    pub revision: u32,
    pub first_seen_at: i64,
    pub observed_at: i64,
    pub impending_since: Option<i64>,
    pub applied_from: Option<String>,
    pub applied_to: Option<String>,
    pub applied_at: Option<i64>,
    /// `impending` | `applied` | none (not in the flagged index).
    pub flag: Option<String>,
}

impl TemplateStateRow {
    pub fn key_of(workspace_id: &str, template_id: &str) -> Key {
        Key::new(workspace_id, template_id)
    }
}

impl Entity for TemplateStateRow {
    const TABLE: &'static str = "template_state";
    const INDEXES: &'static [Index] = &[FLAGGED_TEMPLATES];

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.template_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == FLAGGED_TEMPLATES && self.flag.is_some())
            .then(|| Key::new(&self.workspace_id, &self.template_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRevisionRow {
    pub workspace_id: String,
    pub template_id: String,
    pub revision: u32,
    pub observed_at: i64,
    /// `first_seen`, `category_applied`, `impending`, ...
    pub changes: Vec<String>,
    pub previous_category: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// Snapshot of Meta's `components` (JSON text).
    pub components: Option<String>,
}

impl TemplateRevisionRow {
    /// Sort-key prefix of one Template's revisions.
    pub fn prefix_of(template_id: &str) -> String {
        format!("{template_id}#")
    }
}

impl Entity for TemplateRevisionRow {
    const TABLE: &'static str = "template_revision";

    fn key(&self) -> Key {
        Key::new(
            &self.workspace_id,
            format!(
                "{}{:010}",
                Self::prefix_of(&self.template_id),
                self.revision
            ),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateObservationRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub template_id: String,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// When the fact was first observed (Meta reading time).
    pub observed_at: i64,
    pub recorded_at: i64,
}

impl Entity for TemplateObservationRow {
    const TABLE: &'static str = "template_observation";

    fn key(&self) -> Key {
        Key::new(
            &self.workspace_id,
            format!(
                "{}|{}|{}",
                self.template_id,
                self.category.as_deref().unwrap_or_default(),
                self.correct_category.as_deref().unwrap_or_default()
            ),
        )
    }
}

impl TemplateObservationRow {
    /// Sort-key prefix of one Template's Observations.
    pub fn prefix_of(template_id: &str) -> String {
        format!("{template_id}|")
    }
}
