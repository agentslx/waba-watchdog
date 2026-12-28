//! Acknowledge and resolve, by a Member ("who handled what"). open ->
//! acknowledged -> resolved; open -> resolved. Resolved is final.
//! Acknowledging twice changes nothing.

use crate::domain::entities::alert::{
    Acknowledged, Actor, Alert, AlertState, Resolution, Resolved,
};
use crate::domain::repositories::{AlertRepository, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Acknowledge,
    Resolve,
}

#[derive(Debug, thiserror::Error)]
pub enum ActError {
    #[error("alert not found")]
    NotFound,
    #[error("alert already resolved")]
    AlreadyResolved,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The Alert after `action`; `Ok(None)` = nothing to change.
pub fn transition(
    alert: &Alert,
    action: Action,
    actor: &Actor,
    now: i64,
) -> Result<Option<Alert>, ActError> {
    if alert.state == AlertState::Resolved {
        return Err(ActError::AlreadyResolved);
    }
    let mut next = alert.clone();
    next.updated_at = now;
    match action {
        Action::Acknowledge if alert.state == AlertState::Acknowledged => return Ok(None),
        Action::Acknowledge => {
            next.state = AlertState::Acknowledged;
            next.acknowledged = Some(Acknowledged {
                by: actor.clone(),
                at: now,
            });
        }
        Action::Resolve => {
            next.state = AlertState::Resolved;
            next.resolved = Some(Resolved {
                by: Some(actor.clone()),
                at: now,
                reason: Resolution::ByUser,
                superseded_by: None,
                recovered_to: None,
            });
        }
    }
    Ok(Some(next))
}

/// Applies `action` to a stored Alert (retries once on a concurrent write).
pub async fn act(
    alerts: &dyn AlertRepository,
    workspace_id: &str,
    alert_id: &str,
    action: Action,
    actor: &Actor,
    now: i64,
) -> Result<Alert, ActError> {
    let mut tries = 0;
    loop {
        tries += 1;
        let stored = alerts
            .get(workspace_id, alert_id)
            .await?
            .ok_or(ActError::NotFound)?;
        let Some(next) = transition(&stored.item, action, actor, now)? else {
            return Ok(stored.item);
        };
        match alerts.update(&next, &stored.rev).await {
            Ok(()) => return Ok(next),
            Err(StoreError::Conflict) if tries < 3 => continue,
            Err(e) => return Err(e.into()),
        }
    }
}
