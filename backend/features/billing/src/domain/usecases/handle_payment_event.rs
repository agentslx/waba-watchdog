//! A verified payment-provider webhook (Paddle): dedupe by event id, then
//! take the Subscription snapshot (newest by provider time wins) and
//! announce Entitlement changes.
//!
//! Order: skip if the event id is marked -> publish -> save -> mark the
//! event id. Nothing is marked before the work is done, so an error or a
//! crash anywhere makes the provider's retry run again (at-least-once);
//! every step is idempotent (newest snapshot wins, seat claim once per
//! Workspace) and a re-announce carries the same event id.
//!
//! The `workspace_id` custom data comes from the browser: it counts only
//! with a valid `workspace_token` (or for the Subscription the Workspace
//! already holds). Otherwise the event is acknowledged and ignored.
//!
//! A Subscription bought with the founding-member discount then claims its
//! seat (once per Workspace, so a retry or a later update never counts it
//! twice).

use crate::domain::entities::plan_state::{Applied, PlanState};
use crate::domain::entities::subscription::PaidSubscription;
use crate::domain::repositories::{
    CheckoutBinding, EntitlementsPublisher, FoundingRepository, PaymentEvent, PlanStateRepository,
    ProcessedEvents, StorageError, SubscriptionEvent,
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

/// What a payment event touches (borrowed from the app state).
#[derive(Clone, Copy)]
pub struct PaymentPorts<'a> {
    pub plans: &'a dyn PlanStateRepository,
    pub processed: &'a dyn ProcessedEvents,
    pub publisher: &'a dyn EntitlementsPublisher,
    pub founding: &'a dyn FoundingRepository,
    pub binding: &'a dyn CheckoutBinding,
}

pub async fn handle_payment_event(
    event: &PaymentEvent,
    now: i64,
    ports: PaymentPorts<'_>,
) -> Result<Outcome, StorageError> {
    let PaymentPorts {
        plans,
        processed,
        publisher,
        founding,
        binding,
    } = ports;
    if processed.is_processed(&event.id).await? {
        tracing::info!(event_id = %event.id, "payment event redelivered: dropped");
        return Ok(Outcome::Duplicate);
    }
    let outcome = match &event.subscription {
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
            Some(ws) if !bound(ws, s, plans, binding).await? => {
                tracing::warn!(event_id = %event.id, subscription_id = %s.subscription.id,
                    "subscription workspace_token missing or invalid: ignored");
                Ok(Outcome::Ignored)
            }
            Some(ws) => {
                // Bound: the Workspace is the one our checkout was made for.
                let outcome =
                    apply_subscription(ws, &s.subscription, now, plans, publisher).await?;
                claim_founding_seat(ws, &s.subscription, s.discount_id.as_deref(), now, founding)
                    .await?;
                Ok(outcome)
            }
        },
    }?;
    processed.mark_processed(&event.id, now).await?;
    Ok(outcome)
}

/// The Subscription may change `workspace_id`'s Plan: its token proves our
/// checkout was opened for that Workspace, or the Workspace already holds
/// this very Subscription (bound earlier; survives a key rotation).
async fn bound(
    workspace_id: &str,
    s: &SubscriptionEvent,
    plans: &dyn PlanStateRepository,
    binding: &dyn CheckoutBinding,
) -> Result<bool, StorageError> {
    if s.workspace_token
        .as_deref()
        .is_some_and(|t| binding.verify(workspace_id, t))
    {
        return Ok(true);
    }
    Ok(plans
        .get(workspace_id)
        .await?
        .and_then(|p| p.subscription)
        .is_some_and(|held| held.id == s.subscription.id))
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
