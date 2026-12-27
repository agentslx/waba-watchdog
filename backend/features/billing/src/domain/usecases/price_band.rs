//! The Regional Band a Workspace pays (ticket 34), always decided here from
//! the stored countries of its monitored Phone Numbers, never taken from
//! the client.
//!
//! A band is sold only when the payment provider holds every price that
//! band sells ([`sold_bands`], checked once at cold start). A band without
//! its prices falls back to band A (list prices): never a price the
//! checkout cannot charge.
//!
//! Existing Subscriptions: a band change does nothing on its own (no
//! automatic re-pricing; renewals keep the price bought). A Plan change
//! (other Plan, cycle or WABA count) and a new checkout use the band at that
//! moment.

use shared_entities::entitlements::PlanId;
use shared_entities::regional_band::BandCountries;

use crate::domain::entities::plan::SELF_SERVE;
use crate::domain::entities::regional_band::{Band, band_for, offered};
use crate::domain::entities::subscription::Cycle;
use crate::domain::repositories::{BandCountriesRepository, StorageError};

/// Bands whose prices the provider holds, A first. `has_price(plan,
/// cycle, band)`: the provider can charge it. A is always sold.
pub fn sold_bands(has_price: impl Fn(PlanId, Cycle, Band) -> bool) -> Vec<Band> {
    Band::ALL
        .into_iter()
        .filter(|&band| {
            band == Band::A
                || SELF_SERVE.iter().all(|&plan| {
                    Cycle::ALL
                        .into_iter()
                        .filter(|&cycle| offered(plan, cycle, band))
                        .all(|cycle| has_price(plan, cycle, band))
                })
        })
        .collect()
}

/// The band the Workspace pays now: from its countries, or A when that
/// band is not sold.
pub fn effective_band(countries: Option<&BandCountries>, sold: &[Band]) -> Band {
    let band = countries
        .map(|c| band_for(&c.countries, c.unknown_numbers))
        .unwrap_or(Band::A);
    if sold.contains(&band) { band } else { Band::A }
}

pub async fn workspace_band(
    workspace_id: &str,
    repo: &dyn BandCountriesRepository,
    sold: &[Band],
) -> Result<Band, StorageError> {
    Ok(effective_band(repo.get(workspace_id).await?.as_ref(), sold))
}
