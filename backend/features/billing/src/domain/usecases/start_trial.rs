//! A new Workspace starts the 14-day Pro trial, counted from its creation.
//! Idempotent: reached from `workspace.created` (eager) and from the first
//! read (lazy fallback for a lost or late event, and for local dev where no
//! bus connects the Lambdas).

use crate::domain::entities::plan_state::PlanState;
use crate::domain::repositories::{EntitlementsPublisher, PlanStateRepository, StorageError};

/// How to announce the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announce {
    /// Only when this call created the trial; a publish error is logged.
    /// (Read path: never fail a read over an event.)
    IfCreated,
    /// Always re-announce the current state (same change, same event id)
    /// and fail on publish error, so a redelivery repairs a lost publish.
    /// (Event path.)
    Always,
}

pub async fn start_trial(
    workspace_id: &str,
    created_at: i64,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
    announce: Announce,
) -> Result<PlanState, StorageError> {
    let (state, created) = plans
        .create_if_absent(&PlanState::new_trial(workspace_id, created_at))
        .await?;
    if created {
        tracing::info!(workspace_id, "trial started");
    }
    match announce {
        Announce::Always => publisher.publish(&state.change_event()).await?,
        Announce::IfCreated if created => {
            if let Err(e) = publisher.publish(&state.change_event()).await {
                tracing::error!(workspace_id, error = %e, "entitlements.changed not published");
            }
        }
        Announce::IfCreated => {}
    }
    Ok(state)
}
