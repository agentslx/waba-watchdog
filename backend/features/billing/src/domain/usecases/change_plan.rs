//! Upgrade or downgrade a live Subscription (other Plan, cycle or Agency
//! WABA count). The provider prorates immediately; the returned snapshot is
//! applied at once so the app shows the new Plan without waiting for the
//! webhook (which then matches and changes nothing).
//!
//! Prices: the Workspace's Regional Band now (`usecases::price_band`), not
//! the one the Subscription was bought in. A same Plan, cycle and WABA
//! count is `AlreadyOnPlan` even when the band moved: band changes never
//! re-price a Subscription by themselves.

use shared_entities::entitlements::PlanId;

use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::regional_band::{Band, offered};
use crate::domain::entities::subscription::Cycle;
use crate::domain::repositories::{
    EntitlementsPublisher, PaymentError, PaymentGateway, PlanStateRepository, StorageError,
};
use crate::domain::usecases::checkout::{OrderError, units};
use crate::domain::usecases::handle_payment_event::apply_subscription;

/// How far back the local snapshot of a plan change is stamped (clock
/// skew allowance against Paddle's `occurred_at`).
pub const LOCAL_SNAPSHOT_MARGIN_MS: i64 = 60_000;

#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    #[error("no live subscription")]
    NoSubscription,
    #[error("already on this plan")]
    AlreadyOnPlan,
    #[error(transparent)]
    Order(OrderError),
    #[error(transparent)]
    Payment(#[from] PaymentError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub struct PlanChange {
    pub plan: PlanId,
    pub cycle: Cycle,
    pub wabas: Option<u32>,
    /// The caller's Regional Band.
    pub band: Band,
}

pub async fn change_plan(
    state: &PlanState,
    change: PlanChange,
    now: i64,
    gateway: &dyn PaymentGateway,
    plans: &dyn PlanStateRepository,
    publisher: &dyn EntitlementsPublisher,
) -> Result<(), ChangeError> {
    let wabas = units(change.plan, change.wabas).map_err(ChangeError::Order)?;
    if !offered(change.plan, change.cycle, change.band) {
        return Err(ChangeError::Order(OrderError::CycleNotOffered));
    }
    let live = state
        .live_subscription()
        .ok_or(ChangeError::NoSubscription)?;
    if live.plan == change.plan && live.cycle == change.cycle && live.wabas == wabas {
        return Err(ChangeError::AlreadyOnPlan);
    }
    // Our snapshot has no provider event time, and our clock may run ahead
    // of Paddle's: stamp it a margin back (still after the stored one), so
    // any real event Paddle sends for this Subscription from now on wins.
    let stamp_ms = (now * 1000 - LOCAL_SNAPSHOT_MARGIN_MS).max(live.event_at_ms + 1);
    let updated = gateway
        .change(
            &live.id,
            change.plan,
            change.cycle,
            wabas,
            change.band,
            stamp_ms,
        )
        .await?;
    apply_subscription(&state.workspace_id, &updated, now, plans, publisher).await?;
    Ok(())
}
