//! Outbox delivery: one attempt per due Delivery.
//!
//! 1. Claim: a due, pending Delivery gets `next_attempt_at = now + lease`
//!    with a conditional write. A second runner (the schedule while the
//!    SNS handler sends) loses the write and skips it; a runner that
//!    crashes mid-send leaves the lease, so the attempt is retried after it
//!    (at-least-once).
//! 2. Skip when the Alert was resolved first.
//! 3. Resolve the Channel now (address, language: Channel override >
//!    recipient language > `en`), render, send. A removed Channel fails
//!    is skipped; an owner without email fails it (`recipient_missing`).
//! 4. Record the outcome (`delivery::after_attempt`): delivered, retry
//!    after backoff, or failed (counted in the admin health view).

use crate::domain::entities::alert::AlertState;
use crate::domain::entities::channel::OWNER_EMAIL;
use crate::domain::entities::delivery::{
    Delivery, DeliveryStatus, LEASE_SECS, SendOutcome, after_attempt,
};
use crate::domain::entities::message::OutgoingMessage;
use crate::domain::repositories::{
    AlertRenderer, AlertRepository, AlertSender, ChannelDirectory, ChannelTexts, DeliveryHealth,
    OutboxRepository, PlaybookRepository, StoreError, WorkspaceDirectory,
};
use crate::domain::usecases::playbook::playbook_of;

pub struct DeliverDeps<'a> {
    pub outbox: &'a dyn OutboxRepository,
    pub alerts: &'a dyn AlertRepository,
    pub channels: &'a dyn ChannelDirectory,
    pub workspaces: &'a dyn WorkspaceDirectory,
    pub renderer: &'a dyn AlertRenderer,
    pub sender: &'a dyn AlertSender,
    pub health: &'a dyn DeliveryHealth,
    /// Operator Playbook texts (the version the Alert keeps).
    pub playbooks: &'a dyn PlaybookRepository,
    pub texts: &'a dyn ChannelTexts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    Sent,
    Retrying {
        at: i64,
    },
    Failed,
    Skipped,
    /// Not pending, not due yet, or claimed by another runner.
    NotDue,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeliveryRun {
    pub sent: u32,
    pub retrying: u32,
    pub failed: u32,
    pub skipped: u32,
}

/// One attempt of one Delivery.
pub async fn deliver(
    deps: &DeliverDeps<'_>,
    workspace_id: &str,
    alert_id: &str,
    channel_id: &str,
    now: i64,
) -> Result<Attempt, StoreError> {
    let Some(stored) = deps.outbox.get(workspace_id, alert_id, channel_id).await? else {
        return Ok(Attempt::NotDue);
    };
    if !stored.item.is_due(now) {
        return Ok(Attempt::NotDue);
    }
    let mut claimed = stored.item.clone();
    claimed.next_attempt_at = Some(now + LEASE_SECS);
    let rev = match deps.outbox.save(&claimed, &stored.rev).await {
        Ok(rev) => rev,
        Err(StoreError::Conflict) => return Ok(Attempt::NotDue),
        Err(e) => return Err(e),
    };

    let alert = deps.alerts.get(workspace_id, alert_id).await?;
    let Some(alert) = alert
        .map(|a| a.item)
        .filter(|a| a.state != AlertState::Resolved)
    else {
        let mut skipped = claimed;
        skipped.status = DeliveryStatus::Skipped;
        skipped.next_attempt_at = None;
        deps.outbox.save(&skipped, &rev).await?;
        return Ok(Attempt::Skipped);
    };

    let resolved = deps.channels.resolve(workspace_id, channel_id).await?;
    if resolved.is_none() && channel_id != OWNER_EMAIL {
        // A Member removed the Channel meanwhile.
        let mut skipped = claimed;
        skipped.status = DeliveryStatus::Skipped;
        skipped.next_attempt_at = None;
        deps.outbox.save(&skipped, &rev).await?;
        return Ok(Attempt::Skipped);
    }
    let (outcome, locale) = match resolved {
        None => (
            SendOutcome::Permanent {
                reason: "recipient_missing".into(),
            },
            "en".to_owned(),
        ),
        Some(channel) => {
            let locale = channel.locale().to_owned();
            let timezone = deps.workspaces.timezone(workspace_id).await?;
            let playbook = playbook_of(deps.playbooks, &alert).await?;
            let mut rendered = deps.renderer.render(&alert, &playbook, &locale, &timezone);
            if !channel.channel.is_owner_email() {
                // The owner email says "you own this Workspace"; others not.
                rendered.labels.footer = deps.texts.channel_footer(&rendered.locale);
            }
            let message = OutgoingMessage::compose(&alert, &rendered);
            let outcome = deps.sender.send(&channel.address, &message).await;
            (outcome, rendered.locale)
        }
    };
    let done: Delivery = after_attempt(claimed, outcome, &locale, now);
    deps.outbox.save(&done, &rev).await?;
    Ok(match done.status {
        DeliveryStatus::Delivered => Attempt::Sent,
        DeliveryStatus::Pending => Attempt::Retrying {
            at: done.next_attempt_at.unwrap_or(now),
        },
        DeliveryStatus::Failed => {
            tracing::warn!(
                alert_id,
                channel = done.channel_kind.as_str(),
                attempts = done.attempts,
                reason = done.last_error.as_deref().unwrap_or_default(),
                "Alert delivery failed"
            );
            deps.health.failed().await;
            Attempt::Failed
        }
        DeliveryStatus::Skipped => Attempt::Skipped,
    })
}

/// Every given Delivery once (e.g. right after an Alert opened).
pub async fn deliver_all(
    deps: &DeliverDeps<'_>,
    deliveries: &[Delivery],
    now: i64,
) -> Result<DeliveryRun, StoreError> {
    let mut run = DeliveryRun::default();
    for d in deliveries {
        match deliver(deps, &d.workspace_id, &d.alert_id, &d.channel_id, now).await? {
            Attempt::Sent => run.sent += 1,
            Attempt::Retrying { .. } => run.retrying += 1,
            Attempt::Failed => run.failed += 1,
            Attempt::Skipped => run.skipped += 1,
            Attempt::NotDue => {}
        }
    }
    Ok(run)
}

/// The scheduled outbox run: up to `limit` due Deliveries.
pub async fn deliver_due(
    deps: &DeliverDeps<'_>,
    now: i64,
    limit: usize,
) -> Result<DeliveryRun, StoreError> {
    let due = deps.outbox.due(now, limit).await?;
    deliver_all(deps, &due, now).await
}
