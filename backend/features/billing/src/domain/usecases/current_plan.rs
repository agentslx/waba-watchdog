//! A Workspace's effective Plan, trial, Entitlements, usage and "over limit"
//! flags as of `now`. Read-only: being over a limit never blocks anything.

use shared_entities::entitlements::{Entitlements, PlanId};

use crate::domain::entities::overrides::Override;
use crate::domain::entities::plan_state::{PlanState, Trial};
use crate::domain::entities::subscription::PaidSubscription;
use crate::domain::entities::usage::{OverLimit, Usage, month_of};
use crate::domain::repositories::{FoundingRepository, StorageError, UsageRepository};
use crate::domain::usecases::founding::{FoundingStatus, founding_status};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanSummary {
    pub workspace_id: String,
    pub plan: PlanId,
    pub base_plan: PlanId,
    pub trial: Option<Trial>,
    pub trial_days_left: i64,
    pub trial_ended_at: Option<i64>,
    /// After overrides.
    pub entitlements: Entitlements,
    /// Of the effective Plan, before limit/feature overrides.
    pub plan_entitlements: Entitlements,
    /// Overrides active at `now`.
    pub overrides: Vec<Override>,
    pub usage: Usage,
    pub over_limit: OverLimit,
    pub subscription: Option<PaidSubscription>,
    pub founding: FoundingStatus,
}

pub async fn current_plan(
    state: &PlanState,
    usage: &dyn UsageRepository,
    founding: &dyn FoundingRepository,
    now: i64,
) -> Result<PlanSummary, StorageError> {
    let entitlements = state.entitlements(now);
    let usage = usage.usage(&state.workspace_id, &month_of(now)).await?;
    let trial = state.running_trial(now);
    Ok(PlanSummary {
        workspace_id: state.workspace_id.clone(),
        plan: state.effective_plan(now),
        base_plan: state.base_plan,
        trial_days_left: trial.map(|t| t.days_left(now)).unwrap_or(0),
        trial,
        trial_ended_at: state.trial_ended_at(now),
        plan_entitlements: state.plan_entitlements(now),
        overrides: state.active_overrides(now),
        over_limit: OverLimit::of(&usage, &entitlements.limits),
        entitlements,
        usage,
        subscription: state.subscription.clone(),
        founding: founding_status(&state.workspace_id, founding).await?,
    })
}
