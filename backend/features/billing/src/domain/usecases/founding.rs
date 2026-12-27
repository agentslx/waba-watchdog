//! Founding-member offer: set up the provider discount once, show the
//! counter, claim a seat when a paid Subscription carries the discount.
//! Rules: `entities::founding`.

use serde_json::{Value, json};

use crate::domain::entities::founding::{FOUNDING_LIMIT, FoundingOffer, SeatClaim, founding_terms};
use crate::domain::entities::subscription::{Cycle, PaidSubscription};
use crate::domain::repositories::{FoundingRepository, PaymentGateway, StorageError};
use crate::domain::usecases::discounts::{AdminAction, DiscountError, terms_json};

/// What the app shows for a Workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundingStatus {
    /// An annual checkout now gets the founding price.
    pub available: bool,
    /// The Workspace holds a founding seat.
    pub member: bool,
}

pub async fn founding_status(
    workspace_id: &str,
    repo: &dyn FoundingRepository,
) -> Result<FoundingStatus, StorageError> {
    let Some(offer) = repo.offer().await? else {
        return Ok(FoundingStatus {
            available: false,
            member: false,
        });
    };
    let member = repo.is_member(workspace_id).await?;
    Ok(FoundingStatus {
        available: offer.applies(Cycle::Annual, member),
        member,
    })
}

/// Creates the provider discount and records the offer, once. Repeating it
/// returns the existing offer.
pub async fn set_up_founding(
    by: &AdminAction,
    gateway: &dyn PaymentGateway,
    repo: &dyn FoundingRepository,
) -> Result<FoundingOffer, DiscountError> {
    if let Some(offer) = repo.offer().await? {
        return Ok(offer);
    }
    let terms = founding_terms();
    let discount = gateway.create_discount(&terms).await?;
    let offer = FoundingOffer {
        discount_id: discount.id.clone(),
        limit: FOUNDING_LIMIT,
        claimed: 0,
    };
    let audit = crate::domain::repositories::AuditRecord {
        at: by.now,
        actor: Some(by.admin.clone()),
        action: "billing.founding.set_up",
        target: "founding".to_owned(),
        workspace_id: None,
        before: Value::Null,
        after: json!({"discount_id": discount.id, "limit": FOUNDING_LIMIT, "terms": terms_json(&terms)}),
        reason: by
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
    };
    if !repo.set_up(&offer, by.now, audit).await? {
        // Lost a race with another admin: retire our extra discount.
        if let Err(e) = gateway.archive_discount(&discount.id).await {
            tracing::error!(discount_id = %discount.id, error = %e, "extra founding discount not archived");
        }
    }
    repo.offer()
        .await?
        .ok_or_else(|| DiscountError::Storage(StorageError("founding offer vanished".to_owned())))
}

/// Counts a founding seat when `sub` (reported by the provider) was bought
/// with the founding discount. Safe to repeat: one seat per Workspace.
pub async fn claim_founding_seat(
    workspace_id: &str,
    sub: &PaidSubscription,
    discount_id: Option<&str>,
    now: i64,
    repo: &dyn FoundingRepository,
) -> Result<(), StorageError> {
    let Some(discount_id) = discount_id else {
        return Ok(());
    };
    let Some(offer) = repo.offer().await? else {
        return Ok(());
    };
    if offer.discount_id != discount_id || !sub.grants_access() {
        return Ok(());
    }
    match repo.claim(workspace_id, &sub.id, now).await? {
        SeatClaim::Claimed => tracing::info!(workspace_id, "founding seat claimed"),
        // Paid with the discount after the last seat went (concurrent
        // checkouts): the operator decides (docs/runbooks/paddle-setup.md).
        SeatClaim::Full => tracing::error!(
            workspace_id,
            subscription_id = %sub.id,
            "founding discount used after all seats were taken: no seat"
        ),
        SeatClaim::AlreadyMember | SeatClaim::NoOffer => {}
    }
    Ok(())
}
