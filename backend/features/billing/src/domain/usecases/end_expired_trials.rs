//! Scheduled job: close every trial that ran out, back to the base Plan
//! (Free), and announce it. Idempotent: a closed trial is not listed again;
//! publish-then-save means a crash in between re-announces the same change
//! (same event id) on the next run instead of losing it.

use std::collections::HashSet;

use crate::domain::repositories::{EntitlementsPublisher, PlanStateRepository, StorageError};

const PAGE: usize = 25;

/// Returns how many trials were closed.
pub async fn end_expired_trials(
    now: i64,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
) -> Result<usize, StorageError> {
    let mut seen = HashSet::new();
    let mut closed = 0;
    loop {
        let page = plans.overdue_trials(now, PAGE).await?;
        let fresh: Vec<_> = page
            .into_iter()
            .filter(|s| seen.insert(s.workspace_id.clone()))
            .collect();
        if fresh.is_empty() {
            return Ok(closed);
        }
        for state in fresh {
            let mut ended = state.clone();
            ended.end_trial();
            publisher.publish(&ended.change_event()).await?;
            let saved = plans
                .update(&state.workspace_id, &|s| {
                    if s.trial_overdue(now) {
                        s.end_trial();
                        true
                    } else {
                        false
                    }
                })
                .await?;
            if saved.is_some() {
                closed += 1;
                tracing::info!(workspace_id = %state.workspace_id, "trial ended");
            }
        }
    }
}
