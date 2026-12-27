//! A user runs a Lint: check the draft, count it against the monthly Lint
//! Entitlement (atomic), run the rules. Lint only suggests; it never edits
//! a Template on Meta (advisory only).

use crate::domain::entities::lint::{DraftError, LintLanguage, LintReport, TemplateDraft};
use crate::domain::entities::quota::{LintUsage, lint_limit, month_of, next_month_start};
use crate::domain::repositories::{
    EntitlementsRepository, LintRuleRepository, LintUsageRepository, StoreError,
};
use crate::domain::usecases::run_lint::run_lint;
use shared_entities::entitlements::Limit;

/// Usage counters are kept this long after their month ended.
const USAGE_RETENTION_SECS: i64 = 400 * 86_400;

pub struct LintDeps<'a> {
    pub rules: &'a dyn LintRuleRepository,
    pub usage: &'a dyn LintUsageRepository,
    pub entitlements: &'a dyn EntitlementsRepository,
}

#[derive(Debug, thiserror::Error)]
pub enum LintError {
    #[error("invalid draft: {0}")]
    InvalidDraft(DraftError),
    /// The Plan has no Lint.
    #[error("lint is not in the plan")]
    NotInPlan(LintUsage),
    /// The monthly Lint Entitlement is used up.
    #[error("monthly lint limit reached")]
    LimitReached(LintUsage),
    #[error("storage error: {0}")]
    Storage(String),
}

impl From<StoreError> for LintError {
    fn from(e: StoreError) -> Self {
        LintError::Storage(e.to_string())
    }
}

/// This month's Lint usage of a Workspace.
pub async fn lint_usage(
    deps: &LintDeps<'_>,
    workspace_id: &str,
    now: i64,
) -> Result<LintUsage, StoreError> {
    let period = month_of(now);
    let entitlements = deps.entitlements.get(workspace_id).await?;
    Ok(LintUsage {
        used: deps.usage.used(workspace_id, &period).await?,
        limit: lint_limit(entitlements.as_ref()),
        period,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    /// Counted; Lints this month including this one.
    Counted(u64),
    /// Refused, not counted; Lints this month.
    LimitReached(u64),
}

/// Counts one Lint against `limit` with an atomic add; when that passes a
/// fixed limit the add is taken back. Concurrent reservations never let
/// more than `limit` Lints through.
pub async fn reserve_lint(
    usage: &dyn LintUsageRepository,
    workspace_id: &str,
    period: &str,
    limit: Limit,
    expires_at: i64,
) -> Result<Reserved, StoreError> {
    let used = usage.add(workspace_id, period, 1, expires_at).await?;
    if !limit.exceeded_by(used) {
        return Ok(Reserved::Counted(used));
    }
    let after = usage.add(workspace_id, period, -1, expires_at).await?;
    Ok(Reserved::LimitReached(after))
}

/// Runs a Lint and counts it. An invalid draft or a refused Lint is not
/// counted. The count is reserved with an atomic add; when that goes over a
/// fixed limit it is taken back and the Lint refused, so concurrent Lints
/// never pass the limit.
pub async fn lint_template(
    deps: &LintDeps<'_>,
    workspace_id: &str,
    language: LintLanguage,
    draft: &TemplateDraft,
    now: i64,
) -> Result<(LintReport, LintUsage), LintError> {
    draft.validate().map_err(LintError::InvalidDraft)?;
    let period = month_of(now);
    let entitlements = deps.entitlements.get(workspace_id).await?;
    let limit = lint_limit(entitlements.as_ref());
    let Some(max) = limit else {
        let used = deps.usage.used(workspace_id, &period).await?;
        return Err(LintError::NotInPlan(LintUsage {
            period,
            used,
            limit,
        }));
    };
    let rules = deps.rules.rules(language).await?;
    let expires_at = next_month_start(now) + USAGE_RETENTION_SECS;
    let used = match reserve_lint(deps.usage, workspace_id, &period, max, expires_at).await? {
        Reserved::Counted(used) => used,
        Reserved::LimitReached(used) => {
            return Err(LintError::LimitReached(LintUsage {
                period,
                used,
                limit,
            }));
        }
    };
    let report = run_lint(language, draft, &rules);
    Ok((
        report,
        LintUsage {
            period,
            used,
            limit,
        },
    ))
}
