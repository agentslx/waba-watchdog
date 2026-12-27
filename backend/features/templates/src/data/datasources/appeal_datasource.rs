//! Appeal Pack table (ticket 37). The pack itself is assembled from the
//! Template state tables on every read; only the AI appeal text is stored.
//!
//! - `appeal_draft`: one AI appeal text per Reclassification, key
//!   `<workspace id>` / `<template id>#<revision, 10 digits>` (a new draft
//!   replaces the old one). TTL: 30 days past the appeal deadline.

use infra_db::{Entity, Key};
use serde::{Deserialize, Serialize};

use crate::domain::entities::appeal_pack::AppealDraft;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppealDraftRow {
    pub workspace_id: String,
    pub template_id: String,
    pub revision: u32,
    pub draft: AppealDraft,
    /// Unix seconds (TTL).
    pub expires_at: i64,
}

impl AppealDraftRow {
    pub fn key_of(workspace_id: &str, template_id: &str, revision: u32) -> Key {
        Key::new(workspace_id, format!("{template_id}#{revision:010}"))
    }
}

impl Entity for AppealDraftRow {
    const TABLE: &'static str = "appeal_draft";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.template_id, self.revision)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}
