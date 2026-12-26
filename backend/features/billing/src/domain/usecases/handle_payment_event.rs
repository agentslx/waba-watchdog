//! A verified payment-provider webhook (Paddle): dedupe by event id, then
//! take the Subscription snapshot (newest by provider time wins) and
//! announce Entitlement changes.
//!
//! Order: claim the event id (conditional put) -> publish -> save. A failure
//! after the claim releases it, so the provider's retry runs again; publish
//! before save means a retry re-announces the same change (same event id)
//! instead of losing it.
//!
//! A Subscription bought with the founding-member discount then claims its
//! seat (once per Workspace, so a retry or a later update never counts it
//! twice).

use crate::domain::entities::plan_state::{Applied, PlanState};
use crate::domain::entities::subscription::PaidSubscription;
use crate::domain::repositories::{
    EntitlementsPublisher, FoundingRepository, PaymentEvent, PlanStateRepository, ProcessedEvents,
    StorageError,
};
use crate::domain::usecases::founding::claim_founding_seat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Processed,
    /// The event id was seen before.
    Duplicate,
    /// Nothing to do: not a Subscription event, no Workspace, or older than
    /// what is stored.
    Ignored,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Processed => "processed",
            Outcome::Duplicate => "duplicate",
            Outcome::Ignored => "ignored",
        }
    }
}

pub async fn handle_payment_event(
    event: &PaymentEvent,
    now: i64,
    plans: &dyn PlanStateRepository,
    processed: &dyn ProcessedEvents,
    publisher: &dyn EntitlementsPublisher,
    founding: &dyn FoundingRepository,
) -> Result<Outcome, StorageError> {
    if !processed.claim(&event.id, now).await? {
        tracing::info!(event_id = %event.id, "payment event redelivered: dropped");
        return Ok(Outcome::Duplicate);
    }
    let result = match &event.subscription {
        None => {
            tracing::info!(event_id = %event.id, kind = %event.kind, "payment event acknowledged");
            Ok(Outcome::Ignored)
        }
        Some(s) => match s.workspace_id.as_deref() {
            None => {
                tracing::warn!(event_id = %event.id, subscription_id = %s.subscription.id,
                    "subscription without workspace_id custom data: ignored");
                Ok(Outcome::Ignored)
            }
            Some(ws) => {
                match apply_subscription(ws, &s.subscription, now, plans, publisher).await {
                    Ok(outcome) => claim_founding_seat(
                        ws,
                        &s.subscription,
                        s.discount_id.as_deref(),
                        now,
                        founding,
                    )
                    .await
                    .map(|()| outcome),
                    Err(e) => Err(e),
                }
            }
        },
    };
    if result.is_err()
        && let Err(e) = processed.release(&event.id).await
    {
        tracing::error!(event_id = %event.id, error = %e, "payment event claim not released");
    }
    result
}

/// Takes `sub` for `workspace_id` (also used right after a Plan change).
pub async fn apply_subscription(
    workspace_id: &str,
    sub: &PaidSubscription,
    now: i64,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
) -> Result<Outcome, StorageError> {
    let current = match plans.get(workspace_id).await? {
        Some(s) => s,
        None => {
            plans
                .create_if_absent(&PlanState::free(workspace_id, now))
                .await?
                .0
        }
    };
    let mut next = current;
    match next.apply_subscription(sub) {
        Applied::Ignored => {
            tracing::info!(workspace_id, subscription_id = %sub.id, "stale subscription snapshot ignored");
            return Ok(Outcome::Ignored);
        }
        Applied::PlanChanged => publisher.publish(&next.change_event()).await?,
        Applied::Recorded => {}
    }
    plans
        .update(workspace_id, &|s| {
            s.apply_subscription(sub) != Applied::Ignored
        })
        .await?;
    tracing::info!(workspace_id, plan = %next.base_plan, status = ?sub.status, "subscription applied");
    Ok(Outcome::Processed)
}
