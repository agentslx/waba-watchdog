//! Prices a self-serve purchase for the provider's client-side checkout. The
//! Plan only changes when the provider reports the paid Subscription.
//!
//! Discounts: a Discount Code typed by the buyer is checked with the
//! provider (exists, active, not expired or used up, valid for the Plan and
//! cycle) and passed on by code. Without a code, an annual checkout gets the
//! founding-member discount by id while seats are left
//! (`entities::founding`). A typed code replaces the founding price.
//!
//! The Workspace is always the caller's (never from the request); its
//! `workspace_token` in the custom data proves that to the webhook. The
//! Regional Band is the caller's too (`usecases::price_band`): its price
//! ids are charged, and a cycle the band does not sell (monthly under $15)
//! is refused.

use shared_entities::entitlements::PlanId;

use crate::domain::entities::discount::{RedeemError, normalize_code, valid_code};
use crate::domain::entities::plan::{AGENCY_INCLUDED_WABAS, AGENCY_MAX_WABAS, self_serve};
use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::regional_band::{Band, offered};
use crate::domain::entities::subscription::Cycle;
use crate::domain::repositories::{
    CheckoutBinding, CheckoutOrder, CheckoutSession, FoundingRepository, PaymentError,
    PaymentGateway, StorageError,
};

#[derive(Debug, thiserror::Error)]
pub enum OrderError {
    /// Free or a "contact us" Plan.
    #[error("plan is not self-serve")]
    InvalidPlan,
    /// Agency WABAs outside included..=max.
    #[error("invalid WABA count")]
    InvalidQuantity,
    /// The Workspace's Regional Band does not sell this Plan on this cycle
    /// (discounted monthly under $15: annual only).
    #[error("cycle not offered in this band")]
    CycleNotOffered,
    /// A live Subscription exists: change it instead.
    #[error("workspace already has a subscription")]
    SubscriptionExists,
    #[error(transparent)]
    Discount(#[from] RedeemError),
    #[error(transparent)]
    Payment(#[from] PaymentError),
    #[error(transparent)]
    Storage(#[from] StorageError),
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
    /// The caller's Regional Band (`price_band::workspace_band`).
    pub band: Band,
    pub wabas: Option<u32>,
    pub email: String,
    pub discount_code: Option<String>,
    pub locale: String,
    pub success_url: String,
}

pub async fn start_checkout(
    state: &PlanState,
    input: CheckoutInput,
    now: i64,
    gateway: &dyn PaymentGateway,
    founding: &dyn FoundingRepository,
    binding: &dyn CheckoutBinding,
) -> Result<CheckoutSession, OrderError> {
    let wabas = units(input.plan, input.wabas)?;
    if !offered(input.plan, input.cycle, input.band) {
        return Err(OrderError::CycleNotOffered);
    }
    if state.live_subscription().is_some() {
        return Err(OrderError::SubscriptionExists);
    }
    let offer = founding.offer().await?;
    let (discount_code, discount_id) = match input.discount_code.as_deref().and_then(normalize_code)
    {
        Some(code) => {
            if !valid_code(&code) {
                return Err(RedeemError::Invalid.into());
            }
            let discount = gateway
                .find_discount(&code)
                .await?
                .ok_or(RedeemError::Invalid)?;
            // The founding discount is never redeemable by its (random) code.
            if offer.as_ref().is_some_and(|o| o.discount_id == discount.id) {
                return Err(RedeemError::Invalid.into());
            }
            discount.redeemable(input.plan, input.cycle, now)?;
            (Some(discount.terms.code.unwrap_or(code)), None)
        }
        None => {
            let mut founding_id = None;
            if let Some(o) = offer
                && input.cycle == Cycle::Annual
                && o.applies(input.cycle, founding.is_member(&state.workspace_id).await?)
            {
                founding_id = Some(o.discount_id);
            }
            (None, founding_id)
        }
    };
    Ok(gateway.checkout(&CheckoutOrder {
        workspace_id: state.workspace_id.clone(),
        workspace_token: binding.token(&state.workspace_id),
        plan: input.plan,
        cycle: input.cycle,
        wabas,
        band: input.band,
        email: input.email,
        customer_id: state.subscription.as_ref().map(|s| s.customer_id.clone()),
        discount_code,
        discount_id,
        locale: input.locale,
        success_url: input.success_url,
    })?)
}
