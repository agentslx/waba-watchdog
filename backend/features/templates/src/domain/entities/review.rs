//! AI Lint review job: the LLM review of one draft, run after the request
//! that started it (async job, the app polls it). Counted against the
//! monthly AI Lint Entitlement when started; a failed review gives the
//! count back.

use serde::{Deserialize, Serialize};

use crate::domain::entities::lint::{LintLanguage, LintReport, TemplateDraft};

/// A review not done by then counts as timed out (seconds after start).
/// Longer than the model call timeout and the Lambda limit, so a running
/// review is never failed while it can still finish.
pub const REVIEW_DEADLINE_SECS: i64 = 120;
/// Reviews (and their results) are kept this long.
pub const REVIEW_RETENTION_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    /// Started, waiting for the job.
    Pending,
    /// The job is asking the model.
    Running,
    Done,
    Failed,
}

impl ReviewStatus {
    pub fn finished(self) -> bool {
        matches!(self, ReviewStatus::Done | ReviewStatus::Failed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewFailure {
    /// Not done within [`REVIEW_DEADLINE_SECS`], or the model call timed out.
    TimedOut,
    /// The provider failed or is not configured.
    ProviderError,
    /// The model answer was not the expected JSON.
    InvalidOutput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintReview {
    /// Opaque id (UUID).
    pub id: String,
    pub workspace_id: String,
    pub language: LintLanguage,
    pub status: ReviewStatus,
    /// Unix seconds.
    pub created_at: i64,
    /// `YYYY-MM` the review was counted in (a refund goes there too).
    pub period: String,
    /// The draft, kept only until the review finished.
    pub draft: Option<TemplateDraft>,
    /// Rule and LLM findings merged (`done`).
    pub report: Option<LintReport>,
    pub failure: Option<ReviewFailure>,
}

impl LintReview {
    /// Past [`REVIEW_DEADLINE_SECS`] and not finished.
    pub fn overdue(&self, now: i64) -> bool {
        !self.status.finished() && now > self.created_at + REVIEW_DEADLINE_SECS
    }
}
