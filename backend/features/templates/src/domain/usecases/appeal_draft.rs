//! Appeal Pack from storage, and its AI-drafted appeal text as an async job
//! (same pattern as the AI Lint review, `ai_review`).
//!
//! 1. [`load_pack`]: Template, revisions and category state Observations ->
//!    [`assemble`], with the Lint rules of the Template's language.
//! 2. [`start_draft`]: refused when no model is configured, the Plan has no
//!    AI Lints (`llm_lints_per_month`, the Plan's one LLM budget) or they are
//!    used up; a draft already pending or running is returned as is. Else
//!    counts one (atomic), stores a `pending` draft (replacing a finished
//!    one) and queues the job.
//! 3. [`run_draft`] (the job, at-least-once): claims the draft, assembles
//!    the pack again, asks the model, parses strictly, stores the text.
//! 4. [`current_draft`] (the app polls): one past its deadline is failed.
//!
//! A failed draft gives its count back. Advisory only: the text is for the
//! user to send; nothing is sent to Meta.

use crate::domain::entities::appeal_pack::{AppealDraft, AppealPack};
use crate::domain::entities::quota::{LintUsage, ai_lint_limit, month_of, next_month_start};
use crate::domain::entities::review::{ReviewFailure, ReviewStatus};
use crate::domain::repositories::{
    AiLintUsageReporter, AppealDraftQueue, AppealDraftRepository, EntitlementsRepository,
    LintRuleRepository, LintUsageRepository, LlmReviewer, ReviewerError, StoreError,
    TemplateStateRepository,
};
use crate::domain::usecases::appeal_pack::{
    PackError, PackInput, assemble, draft_prompt, lint_language, parse_draft,
};
use crate::domain::usecases::lint_template::{Reserved, reserve_lint};

/// AI usage counters are kept this long after their month ended.
const USAGE_RETENTION_SECS: i64 = 400 * 86_400;

#[derive(Clone, Copy)]
pub struct PackDeps<'a> {
    pub states: &'a dyn TemplateStateRepository,
    pub rules: &'a dyn LintRuleRepository,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("template not found")]
    TemplateNotFound,
    #[error(transparent)]
    Pack(#[from] PackError),
    #[error(transparent)]
    Storage(#[from] StoreError),
}

/// The Appeal Pack of a Template's Applied Reclassification (`revision`;
/// `None` = the newest).
pub async fn load_pack(
    deps: PackDeps<'_>,
    workspace_id: &str,
    template_id: &str,
    revision: Option<u32>,
    now: i64,
) -> Result<AppealPack, LoadError> {
    let Some(record) = deps.states.get(workspace_id, template_id).await? else {
        return Err(LoadError::TemplateNotFound);
    };
    let history = deps.states.history(workspace_id, template_id).await?;
    let observations = deps.states.observations(workspace_id, template_id).await?;
    let rules = match lint_language(&record) {
        Some(language) => deps.rules.rules(language).await?,
        None => Vec::new(),
    };
    Ok(assemble(
        &PackInput {
            record: &record,
            history: &history,
            observations: &observations,
            revision,
            rules: &rules,
        },
        now,
    )?)
}

pub struct DraftDeps<'a> {
    pub pack: PackDeps<'a>,
    /// AI uses per Workspace and month (shared with AI Lint).
    pub usage: &'a dyn LintUsageRepository,
    pub entitlements: &'a dyn EntitlementsRepository,
    pub drafts: &'a dyn AppealDraftRepository,
    /// `None`: no model configured (or switched off).
    pub reviewer: Option<&'a dyn LlmReviewer>,
    pub queue: &'a dyn AppealDraftQueue,
    pub reporter: &'a dyn AiLintUsageReporter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftStart {
    Unavailable(LintUsage),
    NotInPlan(LintUsage),
    LimitReached(LintUsage),
    /// Counted and queued (or already failed when it could not be queued),
    /// or the one already pending / running (not counted again).
    Started(Box<AppealDraft>, LintUsage),
}

/// This month's AI usage (AI Lints + AI appeal texts) of a Workspace.
pub async fn draft_usage(
    deps: &DraftDeps<'_>,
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

/// Starts an AI appeal text for `pack`. `draft_id`: a fresh opaque id.
pub async fn start_draft(
    deps: &DraftDeps<'_>,
    workspace_id: &str,
    pack: &AppealPack,
    draft_id: String,
    now: i64,
) -> Result<DraftStart, StoreError> {
    let usage = draft_usage(deps, workspace_id, now).await?;
    if deps.reviewer.is_none() {
        return Ok(DraftStart::Unavailable(usage));
    }
    let Some(limit) = usage.limit else {
        return Ok(DraftStart::NotInPlan(usage));
    };
    let template_id = &pack.template.template_id;
    let revision = pack.reclassification.revision;
    let existing = current_draft(deps, workspace_id, template_id, revision, now).await?;
    if let Some(d) = &existing
        && !d.status.finished()
    {
        return Ok(DraftStart::Started(Box::new(d.clone()), usage));
    }
    let expires_at = next_month_start(now) + USAGE_RETENTION_SECS;
    let used =
        match reserve_lint(deps.usage, workspace_id, &usage.period, limit, expires_at).await? {
            Reserved::Counted(used) => used,
            Reserved::LimitReached(used) => {
                return Ok(DraftStart::LimitReached(LintUsage { used, ..usage }));
            }
        };
    let mut draft = AppealDraft {
        id: draft_id,
        workspace_id: workspace_id.to_owned(),
        template_id: template_id.clone(),
        revision,
        status: ReviewStatus::Pending,
        created_at: now,
        period: usage.period.clone(),
        text: None,
        failure: None,
    };
    let stored = match &existing {
        None => deps.drafts.create(&draft).await,
        Some(old) => deps.drafts.replace(&draft, old.status).await,
    };
    if let Err(e) = stored {
        refund(deps, &draft, false).await;
        return match e {
            // Another start won meanwhile: show that one.
            StoreError::Conflict => {
                match deps.drafts.get(workspace_id, template_id, revision).await? {
                    Some(current) => Ok(DraftStart::Started(Box::new(current), usage)),
                    None => Err(StoreError::Conflict),
                }
            }
            e => Err(e),
        };
    }
    report(deps, &draft, 1, "counted").await;
    let mut usage = LintUsage { used, ..usage };
    if let Err(e) = deps
        .queue
        .enqueue(workspace_id, template_id, revision, &draft.id)
        .await
    {
        tracing::error!(error = %e, "appeal draft could not be queued");
        if let Some(failed) = fail(deps, &draft, ReviewFailure::ProviderError).await? {
            draft = failed;
            usage.used = usage.used.saturating_sub(1);
        }
    }
    Ok(DraftStart::Started(Box::new(draft), usage))
}

/// The job: runs the pending draft `draft_id` once. Redeliveries, replaced
/// drafts and drafts already claimed are no-ops.
pub async fn run_draft(
    deps: &DraftDeps<'_>,
    workspace_id: &str,
    template_id: &str,
    revision: u32,
    draft_id: &str,
    now: i64,
) -> Result<(), StoreError> {
    let Some(draft) = deps.drafts.get(workspace_id, template_id, revision).await? else {
        return Ok(());
    };
    if draft.id != draft_id || draft.status != ReviewStatus::Pending {
        return Ok(());
    }
    if draft.overdue(now) {
        fail(deps, &draft, ReviewFailure::TimedOut).await?;
        return Ok(());
    }
    let running = AppealDraft {
        status: ReviewStatus::Running,
        ..draft
    };
    match deps.drafts.replace(&running, ReviewStatus::Pending).await {
        Ok(()) => {}
        Err(StoreError::Conflict) => return Ok(()),
        Err(e) => return Err(e),
    }
    let Some(reviewer) = deps.reviewer else {
        fail(deps, &running, ReviewFailure::ProviderError).await?;
        return Ok(());
    };
    let pack = match load_pack(deps.pack, workspace_id, template_id, Some(revision), now).await {
        Ok(pack) => pack,
        Err(LoadError::Storage(e)) => {
            fail(deps, &running, ReviewFailure::ProviderError).await?;
            return Err(e);
        }
        Err(_) => {
            fail(deps, &running, ReviewFailure::ProviderError).await?;
            return Ok(());
        }
    };
    let answer = match reviewer.review(&draft_prompt(&pack)).await {
        Ok(answer) => answer,
        Err(e) => {
            tracing::warn!(error = %e, "appeal draft: model call failed");
            let failure = match e {
                ReviewerError::Timeout => ReviewFailure::TimedOut,
                ReviewerError::Provider(_) => ReviewFailure::ProviderError,
            };
            fail(deps, &running, failure).await?;
            return Ok(());
        }
    };
    let text = match parse_draft(&answer) {
        Ok(text) => text,
        Err(e) => {
            // Never log the answer (it quotes the Template).
            tracing::warn!(error = %e, "appeal draft: model answer refused");
            fail(deps, &running, ReviewFailure::InvalidOutput).await?;
            return Ok(());
        }
    };
    let done = AppealDraft {
        status: ReviewStatus::Done,
        text: Some(text),
        ..running
    };
    match deps.drafts.replace(&done, ReviewStatus::Running).await {
        Ok(()) | Err(StoreError::Conflict) => Ok(()),
        Err(e) => Err(e),
    }
}

/// The draft of a Reclassification; one past its deadline is failed
/// (`timed_out`) here, so the app always gets an end.
pub async fn current_draft(
    deps: &DraftDeps<'_>,
    workspace_id: &str,
    template_id: &str,
    revision: u32,
    now: i64,
) -> Result<Option<AppealDraft>, StoreError> {
    let Some(draft) = deps.drafts.get(workspace_id, template_id, revision).await? else {
        return Ok(None);
    };
    if !draft.overdue(now) {
        return Ok(Some(draft));
    }
    match fail(deps, &draft, ReviewFailure::TimedOut).await? {
        Some(failed) => Ok(Some(failed)),
        None => deps.drafts.get(workspace_id, template_id, revision).await,
    }
}

async fn fail(
    deps: &DraftDeps<'_>,
    draft: &AppealDraft,
    failure: ReviewFailure,
) -> Result<Option<AppealDraft>, StoreError> {
    let failed = AppealDraft {
        status: ReviewStatus::Failed,
        failure: Some(failure),
        text: None,
        ..draft.clone()
    };
    match deps.drafts.replace(&failed, draft.status).await {
        Ok(()) => {
            refund(deps, &failed, true).await;
            Ok(Some(failed))
        }
        Err(StoreError::Conflict) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Gives the count back (best effort).
async fn refund(deps: &DraftDeps<'_>, draft: &AppealDraft, reported: bool) {
    let expires_at = next_month_start(draft.created_at) + USAGE_RETENTION_SECS;
    if let Err(e) = deps
        .usage
        .add(&draft.workspace_id, &draft.period, -1, expires_at)
        .await
    {
        tracing::error!(error = %e, "appeal draft refund failed");
    }
    if reported {
        report(deps, draft, -1, "refunded").await;
    }
}

/// Reports the usage change to billing (best effort).
async fn report(deps: &DraftDeps<'_>, draft: &AppealDraft, delta: i64, what: &str) {
    let event_id = format!("appeal_draft.{}.{what}", draft.id);
    if let Err(e) = deps
        .reporter
        .report(&draft.workspace_id, &draft.period, delta, &event_id)
        .await
    {
        tracing::error!(error = %e, "appeal draft usage report failed");
    }
}
