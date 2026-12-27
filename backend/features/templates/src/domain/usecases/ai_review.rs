//! AI Lint: the LLM review on top of the rules, as an async job.
//!
//! 1. [`start_ai_review`] (in the Lint request): refused when no model is
//!    configured (`Unavailable`), the Plan has no AI Lints (`NotInPlan`) or
//!    the month's AI Lint Entitlement is used up (`LimitReached`); else
//!    counts one AI Lint (atomic, [`reserve_lint`]), stores a `pending`
//!    review with the draft and queues the job.
//! 2. [`run_ai_review`] (the job, at-least-once): claims the review
//!    (`pending` -> `running`, one winner), runs the rules, asks the model,
//!    parses its answer strictly and stores the merged report (`done`).
//! 3. [`ai_review`] (the app polls): the review; one past its deadline is
//!    failed as `timed_out`.
//!
//! A failed review gives its AI Lint back. The draft is dropped from the
//! stored review once it finished. Advisory only: nothing is sent to Meta.

use crate::domain::entities::lint::{LintLanguage, TemplateDraft};
use crate::domain::entities::quota::{LintUsage, ai_lint_limit, month_of, next_month_start};
use crate::domain::entities::review::{
    LintReview, REVIEW_RETENTION_SECS, ReviewFailure, ReviewStatus,
};
use crate::domain::repositories::{
    AiLintUsageReporter, EntitlementsRepository, LintReviewRepository, LintRuleRepository,
    LintUsageRepository, LlmReviewer, ReviewQueue, ReviewerError, StoreError,
};
use crate::domain::usecases::lint_template::{Reserved, reserve_lint};
use crate::domain::usecases::llm_review::{merge_review, parse_review, review_prompt};
use crate::domain::usecases::run_lint::run_lint;

/// AI Lint counters are kept this long after their month ended.
const USAGE_RETENTION_SECS: i64 = 400 * 86_400;

pub struct AiDeps<'a> {
    pub rules: &'a dyn LintRuleRepository,
    /// AI Lints per Workspace and month (not the rule-based counter).
    pub usage: &'a dyn LintUsageRepository,
    pub entitlements: &'a dyn EntitlementsRepository,
    pub reviews: &'a dyn LintReviewRepository,
    /// `None`: no model configured; rule Lint keeps working.
    pub reviewer: Option<&'a dyn LlmReviewer>,
    pub queue: &'a dyn ReviewQueue,
    pub reporter: &'a dyn AiLintUsageReporter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiStart {
    /// No model configured (or switched off).
    Unavailable(LintUsage),
    NotInPlan(LintUsage),
    LimitReached(LintUsage),
    /// Counted and queued (or already failed when it could not be queued).
    Started(Box<LintReview>, LintUsage),
}

/// This month's AI Lint usage of a Workspace.
pub async fn ai_usage(
    deps: &AiDeps<'_>,
    workspace_id: &str,
    now: i64,
) -> Result<LintUsage, StoreError> {
    let period = month_of(now);
    let entitlements = deps.entitlements.get(workspace_id).await?;
    Ok(LintUsage {
        used: deps.usage.used(workspace_id, &period).await?,
        limit: ai_lint_limit(entitlements.as_ref()),
        period,
    })
}

/// Starts an AI review of a draft already checked by the rule Lint.
/// `review_id`: a fresh opaque id.
pub async fn start_ai_review(
    deps: &AiDeps<'_>,
    workspace_id: &str,
    review_id: String,
    language: LintLanguage,
    draft: &TemplateDraft,
    now: i64,
) -> Result<AiStart, StoreError> {
    let usage = ai_usage(deps, workspace_id, now).await?;
    if deps.reviewer.is_none() {
        return Ok(AiStart::Unavailable(usage));
    }
    let Some(limit) = usage.limit else {
        return Ok(AiStart::NotInPlan(usage));
    };
    let expires_at = next_month_start(now) + USAGE_RETENTION_SECS;
    let used =
        match reserve_lint(deps.usage, workspace_id, &usage.period, limit, expires_at).await? {
            Reserved::Counted(used) => used,
            Reserved::LimitReached(used) => {
                return Ok(AiStart::LimitReached(LintUsage { used, ..usage }));
            }
        };
    let mut review = LintReview {
        id: review_id,
        workspace_id: workspace_id.to_owned(),
        language,
        status: ReviewStatus::Pending,
        created_at: now,
        period: usage.period.clone(),
        draft: Some(draft.clone()),
        report: None,
        failure: None,
    };
    if let Err(e) = deps.reviews.create(&review).await {
        refund(deps, &review, false).await;
        return Err(e);
    }
    report(deps, &review, 1, "counted").await;
    let mut usage = LintUsage { used, ..usage };
    if let Err(e) = deps.queue.enqueue(workspace_id, &review.id).await {
        tracing::error!(error = %e, "ai lint review could not be queued");
        if let Some(failed) = fail(deps, &review, ReviewFailure::ProviderError).await? {
            review = failed;
            usage.used = usage.used.saturating_sub(1);
        }
    }
    Ok(AiStart::Started(Box::new(review), usage))
}

/// The job: runs a pending review once. Redeliveries and reviews already
/// claimed or finished are no-ops.
pub async fn run_ai_review(
    deps: &AiDeps<'_>,
    workspace_id: &str,
    review_id: &str,
    now: i64,
) -> Result<(), StoreError> {
    let Some(review) = deps.reviews.get(workspace_id, review_id).await? else {
        return Ok(());
    };
    if review.status != ReviewStatus::Pending {
        return Ok(());
    }
    if review.overdue(now) {
        fail(deps, &review, ReviewFailure::TimedOut).await?;
        return Ok(());
    }
    let running = LintReview {
        status: ReviewStatus::Running,
        ..review.clone()
    };
    match deps.reviews.replace(&running, ReviewStatus::Pending).await {
        Ok(()) => {}
        Err(StoreError::Conflict) => return Ok(()),
        Err(e) => return Err(e),
    }
    let (Some(reviewer), Some(draft)) = (deps.reviewer, running.draft.as_ref()) else {
        fail(deps, &running, ReviewFailure::ProviderError).await?;
        return Ok(());
    };
    let rules = deps.rules.rules(running.language).await?;
    let rule_report = run_lint(running.language, draft, &rules);
    let prompt = review_prompt(running.language, draft, &rule_report.findings);
    let answer = match reviewer.review(&prompt).await {
        Ok(answer) => answer,
        Err(e) => {
            tracing::warn!(error = %e, "ai lint review: model call failed");
            let failure = match e {
                ReviewerError::Timeout => ReviewFailure::TimedOut,
                ReviewerError::Provider(_) => ReviewFailure::ProviderError,
            };
            fail(deps, &running, failure).await?;
            return Ok(());
        }
    };
    let llm = match parse_review(draft, &answer) {
        Ok(findings) => findings,
        Err(e) => {
            // The answer itself may quote the draft: never log it.
            tracing::warn!(error = %e, "ai lint review: model answer refused");
            fail(deps, &running, ReviewFailure::InvalidOutput).await?;
            return Ok(());
        }
    };
    let done = LintReview {
        status: ReviewStatus::Done,
        draft: None,
        report: Some(merge_review(rule_report, llm)),
        ..running
    };
    match deps.reviews.replace(&done, ReviewStatus::Running).await {
        // Failed as overdue meanwhile: that result stands.
        Ok(()) | Err(StoreError::Conflict) => Ok(()),
        Err(e) => Err(e),
    }
}

/// A review of the Workspace and this month's AI Lint usage. An overdue
/// review is failed (`timed_out`) here, so the app always gets an end.
pub async fn ai_review(
    deps: &AiDeps<'_>,
    workspace_id: &str,
    review_id: &str,
    now: i64,
) -> Result<Option<(LintReview, LintUsage)>, StoreError> {
    let Some(mut review) = deps.reviews.get(workspace_id, review_id).await? else {
        return Ok(None);
    };
    if review.overdue(now) {
        review = match fail(deps, &review, ReviewFailure::TimedOut).await? {
            Some(failed) => failed,
            None => match deps.reviews.get(workspace_id, review_id).await? {
                Some(current) => current,
                None => return Ok(None),
            },
        };
    }
    let usage = ai_usage(deps, workspace_id, now).await?;
    Ok(Some((review, usage)))
}

/// Unix seconds when a review row may be deleted.
pub fn review_expires_at(review: &LintReview) -> i64 {
    review.created_at + REVIEW_RETENTION_SECS
}

/// Marks the review failed (only from its current status, one winner) and
/// gives the AI Lint back. `None`: another transition won.
async fn fail(
    deps: &AiDeps<'_>,
    review: &LintReview,
    failure: ReviewFailure,
) -> Result<Option<LintReview>, StoreError> {
    let failed = LintReview {
        status: ReviewStatus::Failed,
        failure: Some(failure),
        draft: None,
        report: None,
        ..review.clone()
    };
    match deps.reviews.replace(&failed, review.status).await {
        Ok(()) => {
            refund(deps, &failed, true).await;
            Ok(Some(failed))
        }
        Err(StoreError::Conflict) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Takes the AI Lint back (best effort: a lost refund only costs the user
/// one AI Lint, never blocks anything).
async fn refund(deps: &AiDeps<'_>, review: &LintReview, reported: bool) {
    let expires_at = next_month_start(review.created_at) + USAGE_RETENTION_SECS;
    if let Err(e) = deps
        .usage
        .add(&review.workspace_id, &review.period, -1, expires_at)
        .await
    {
        tracing::error!(error = %e, "ai lint refund failed");
    }
    if reported {
        report(deps, review, -1, "refunded").await;
    }
}

/// Reports a usage change to billing (best effort: billing's view only).
async fn report(deps: &AiDeps<'_>, review: &LintReview, delta: i64, what: &str) {
    let event_id = format!("lint_review.{}.{what}", review.id);
    if let Err(e) = deps
        .reporter
        .report(&review.workspace_id, &review.period, delta, &event_id)
        .await
    {
        tracing::error!(error = %e, "ai lint usage report failed");
    }
}
