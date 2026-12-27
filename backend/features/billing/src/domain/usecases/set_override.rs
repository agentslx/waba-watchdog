//! An admin sets or clears a Plan/Entitlement override of a Workspace.
//! The change and its audit entry are stored together; then the new
//! Entitlements are announced (`entitlements.changed`, reason
//! `override_changed`). Clearing an override that does not exist changes
//! nothing (no event, no audit entry).

use serde_json::Value;

use crate::domain::entities::overrides::{Admin, Override, OverrideTarget, OverrideValue};
use crate::domain::entities::plan_state::PlanState;
use crate::domain::repositories::{
    AuditRecord, EntitlementsPublisher, PlanStateRepository, StorageError,
};

/// Longest accepted reason (characters).
pub const MAX_REASON: usize = 500;

#[derive(Debug, Clone)]
pub struct OverrideRequest {
    pub target: OverrideTarget,
    /// `None`: clear the override.
    pub value: Option<OverrideValue>,
    pub reason: String,
    pub expires_at: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum OverrideError {
    #[error("workspace has no plan")]
    NotFound,
    #[error("reason required")]
    ReasonRequired,
    #[error("reason too long")]
    ReasonTooLong,
    #[error("expiry must be in the future")]
    InvalidExpiry,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub async fn set_override(
    workspace_id: &str,
    req: OverrideRequest,
    admin: Admin,
    now: i64,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
) -> Result<PlanState, OverrideError> {
    let reason = req.reason.trim().to_owned();
    if reason.is_empty() {
        return Err(OverrideError::ReasonRequired);
    }
    if reason.chars().count() > MAX_REASON {
        return Err(OverrideError::ReasonTooLong);
    }
    if req.value.is_some() && req.expires_at.is_some_and(|e| e <= now) {
        return Err(OverrideError::InvalidExpiry);
    }
    let Some(current) = plans.get(workspace_id).await? else {
        return Err(OverrideError::NotFound);
    };
    let target = req.target;
    let record = |action, before: Value, after: Value| AuditRecord {
        at: now,
        actor: Some(admin.clone()),
        action,
        target: target.as_string(),
        workspace_id: Some(workspace_id.to_owned()),
        before,
        after,
        reason: Some(reason.clone()),
    };
    let audit_of = |o: Option<Override>| o.map(|o| o.audit_json()).unwrap_or(Value::Null);
    let change = |s: &mut PlanState| match req.value {
        Some(value) => {
            let o = Override {
                target,
                value,
                reason: reason.clone(),
                set_by: admin.clone(),
                set_at: now,
                expires_at: req.expires_at,
            };
            let after = o.audit_json();
            let before = s.set_override(o, now);
            vec![record("billing.override.set", audit_of(before), after)]
        }
        None => match s.clear_override(target, now) {
            Some(before) => vec![record(
                "billing.override.cleared",
                before.audit_json(),
                Value::Null,
            )],
            None => vec![],
        },
    };
    let Some(saved) = plans.update_audited(workspace_id, &change).await? else {
        return Ok(current);
    };
    tracing::info!(workspace_id, target = %target.as_string(), "override changed");
    // Best effort: the change is saved; the next change re-announces the
    // full snapshot.
    if let Err(e) = publisher.publish(&saved.change_event()).await {
        tracing::error!(workspace_id, error = %e, "entitlements.changed not published");
    }
    Ok(saved)
}
