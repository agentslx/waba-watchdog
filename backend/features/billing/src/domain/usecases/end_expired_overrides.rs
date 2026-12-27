//! Scheduled job: remove every override that reached its expiry, audit it
//! (actor: the platform) and announce the new Entitlements (reason
//! `override_expired`). Reads already ignore expired overrides; this job
//! records and announces. Publish-then-save as in `end_expired_trials`, so
//! a crash in between re-announces the same change (same event id).

use std::collections::HashSet;

use serde_json::Value;

use crate::domain::entities::plan_state::PlanState;
use crate::domain::repositories::{
    AuditRecord, EntitlementsPublisher, PlanStateRepository, StorageError,
};

const PAGE: usize = 25;

/// Returns how many Workspaces had overrides removed.
pub async fn end_expired_overrides(
    now: i64,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
) -> Result<usize, StorageError> {
    let mut seen = HashSet::new();
    let mut done = 0;
    loop {
        let page = plans.overdue_overrides(now, PAGE).await?;
        let fresh: Vec<_> = page
            .into_iter()
            .filter(|s| seen.insert(s.workspace_id.clone()))
            .collect();
        if fresh.is_empty() {
            return Ok(done);
        }
        for state in fresh {
            let mut expected = state.clone();
            if expected.expire_overrides(now).is_empty() {
                continue;
            }
            publisher.publish(&expected.change_event()).await?;
            let change = |s: &mut PlanState| {
                s.expire_overrides(now)
                    .into_iter()
                    .map(|o| AuditRecord {
                        at: o.expires_at.unwrap_or(now),
                        actor: None,
                        action: "billing.override.expired",
                        target: o.target.as_string(),
                        workspace_id: Some(s.workspace_id.clone()),
                        before: o.audit_json(),
                        after: Value::Null,
                        reason: Some(o.reason),
                    })
                    .collect()
            };
            if plans
                .update_audited(&state.workspace_id, &change)
                .await?
                .is_some()
            {
                done += 1;
                tracing::info!(workspace_id = %state.workspace_id, "overrides expired");
            }
        }
    }
}
