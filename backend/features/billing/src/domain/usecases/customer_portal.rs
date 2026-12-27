//! The provider's customer portal (payment method, invoices, cancel) for
//! the Workspace's customer. Needs a Subscription (current or ended).

use crate::domain::entities::plan_state::PlanState;
use crate::domain::repositories::{PaymentError, PaymentGateway};

#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    #[error("workspace has no subscription")]
    NoSubscription,
    #[error(transparent)]
    Payment(#[from] PaymentError),
}

pub async fn customer_portal(
    state: &PlanState,
    gateway: &dyn PaymentGateway,
) -> Result<String, PortalError> {
    let sub = state
        .subscription
        .as_ref()
        .ok_or(PortalError::NoSubscription)?;
    Ok(gateway.portal_url(&sub.customer_id).await?)
}
