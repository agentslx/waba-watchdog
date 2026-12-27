//! Appeal Pack events, published and consumed by `templates` itself (its
//! async job for the AI-drafted appeal text). Kept here like every event
//! schema.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `appeal_pack.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::AppealDraftRequested`]: `templates` drafts the
    /// appeal text of one Reclassification. Envelope id
    /// `appeal_pack.draft_requested:<draft id>`.
    pub const APPEAL_DRAFT_REQUESTED: &str = "appeal_pack.draft_requested";
}

/// The job of one AI appeal text. Carries no Template content (it stays in
/// the `templates` tables).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppealDraftRequested {
    pub workspace_id: String,
    pub template_id: String,
    /// The Reclassification's revision.
    pub revision: u32,
    /// Opaque id of the draft attempt.
    pub draft_id: String,
}
