//! Prices a self-serve purchase for the provider's client-side checkout. The
//! Plan only changes when the provider reports the paid Subscription.

use shared_entities::entitlements::PlanId;

use crate::domain::entities::plan::{AGENCY_INCLUDED_WABAS, AGENCY_MAX_WABAS, self_serve};
use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::subscription::Cycle;
use crate::domain::repositories::{CheckoutOrder, CheckoutSession, PaymentError, PaymentGateway};

#[derive(Debug, thiserror::Error)]
pub enum OrderError {
    /// Free or a "contact us" Plan.
    #[error("plan is not self-serve")]
    InvalidPlan,
    /// Agency WABAs outside included..=max.
    #[error("invalid WABA count")]
    InvalidQuantity,
    /// A live Subscription exists: change it instead.
    #[error("workspace already has a subscription")]
    SubscriptionExists,
    #[error(transparent)]
    Payment(#[from] PaymentError),
}

/// Units for `plan`: on Agency the WABA count (default the included ones),
/// else 1.
pub fn units(plan: PlanId, wabas: Option<u32>) -> Result<u32, OrderError> {
    if !self_serve(plan) {
        return Err(OrderError::InvalidPlan);
    }
    if plan != PlanId::Agency {
        return Ok(1);
    }
    let wabas = wabas.unwrap_or(AGENCY_INCLUDED_WABAS);
    if (AGENCY_INCLUDED_WABAS..=AGENCY_MAX_WABAS).contains(&wabas) {
        Ok(wabas)
    } else {
        Err(OrderError::InvalidQuantity)
    }
}

pub struct CheckoutInput {
    pub plan: PlanId,
    pub cycle: Cycle,
    pub wabas: Option<u32>,
    pub email: String,
    pub discount_code: Option<String>,
    pub locale: String,
    pub success_url: String,
}

pub fn start_checkout(
    state: &PlanState,
    input: CheckoutInput,
    gateway: &dyn PaymentGateway,
) -> Result<CheckoutSession, OrderError> {
    let wabas = units(input.plan, input.wabas)?;
    if state.live_subscription().is_some() {
        return Err(OrderError::SubscriptionExists);
    }
    Ok(gateway.checkout(&CheckoutOrder {
        workspace_id: state.workspace_id.clone(),
        plan: input.plan,
        cycle: input.cycle,
        wabas,
        email: input.email,
        customer_id: state.subscription.as_ref().map(|s| s.customer_id.clone()),
        discount_code: input.discount_code,
        locale: input.locale,
        success_url: input.success_url,
    })?)
}
