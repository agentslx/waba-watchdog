//! Upgrade or downgrade a live Subscription (other Plan, cycle or Agency
//! WABA count). The provider prorates immediately; the returned snapshot is
//! applied at once so the app shows the new Plan without waiting for the
//! webhook (which then matches and changes nothing).

use shared_entities::entitlements::PlanId;

use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::subscription::Cycle;
use crate::domain::repositories::{
    EntitlementsPublisher, PaymentError, PaymentGateway, PlanStateRepository, StorageError,
};
use crate::domain::usecases::checkout::{OrderError, units};
use crate::domain::usecases::handle_payment_event::apply_subscription;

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
    let live = state
        .live_subscription()
        .ok_or(ChangeError::NoSubscription)?;
    if live.plan == change.plan && live.cycle == change.cycle && live.wabas == wabas {
        return Err(ChangeError::AlreadyOnPlan);
    }
    let updated = gateway
        .change(&live.id, change.plan, change.cycle, wabas, now * 1000)
        .await?;
    apply_subscription(&state.workspace_id, &updated, now, plans, publisher).await?;
    Ok(())
}
