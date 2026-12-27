//! Lint events, published by `templates`. Other domains depend on this
//! schema, never on the `templates` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `lint.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::LintReviewRequested`]: `templates` runs the AI Lint
    /// review as its own async job (it publishes and consumes this). Envelope
    /// id `lint.review_requested:<review id>`.
    pub const LINT_REVIEW_REQUESTED: &str = "lint.review_requested";
    /// Payload [`super::AiLintUsage`]: an AI Lint counted (+1) or given back
    /// (-1, failed review). `billing` adds it to its monthly usage. Envelope
    /// id = `AiLintUsage::event_id` (stable: consumers drop redeliveries).
    pub const AI_LINT_USAGE: &str = "lint.ai_usage";
}

/// The job of one AI Lint review. Carries no draft (it stays in the
/// `templates` table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintReviewRequested {
    pub workspace_id: String,
    pub review_id: String,
}

/// A change of a Workspace's AI Lint count in one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiLintUsage {
    pub workspace_id: String,
    /// `YYYY-MM` (UTC).
    pub period: String,
    /// +1 counted, -1 given back.
    pub delta: i64,
    /// Stable per change (`lint_review.<id>.counted|refunded`).
    pub event_id: String,
}
