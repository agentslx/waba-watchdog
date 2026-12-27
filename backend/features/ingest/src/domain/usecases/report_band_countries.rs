//! Tells `billing` the countries of the Workspace's monitored Phone Numbers
//! (Regional Band input, ticket 34) after the set of numbers changed. Sends
//! the full current set (a snapshot), so a lost or late report is repaired
//! by the next one. Only ISO country codes leave `ingest`, never numbers.
//!
//! A number's country comes from its display number (libphonenumber, same
//! rule as `recipient_country`: `None` unless certain). Best effort: a
//! failure is logged and never fails the connection change; `billing`
//! keeps the last snapshot it got.

use shared_entities::regional_band::BandCountries;

use crate::domain::entities::recipient::recipient_country;
use crate::domain::repositories::{BandCountryReports, ConnectionAdmin};

/// Country of a Meta display number such as `+91 98765 43210`.
pub fn phone_number_country(display: &str) -> Option<String> {
    let digits: String = display.chars().filter(char::is_ascii_digit).collect();
    recipient_country(&digits)
}

pub async fn report_band_countries(
    connections: &dyn ConnectionAdmin,
    reports: &dyn BandCountryReports,
    workspace_id: &str,
    now: i64,
) {
    let views = match connections.list(workspace_id).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "band countries not reported: listing failed");
            return;
        }
    };
    let numbers = views
        .iter()
        .flat_map(|c| &c.wabas)
        .flat_map(|w| &w.phone_numbers)
        .map(|p| {
            p.display_phone_number
                .as_deref()
                .and_then(phone_number_country)
        });
    let countries = BandCountries::of_numbers(workspace_id, numbers, now);
    if let Err(e) = reports.report(&countries).await {
        tracing::warn!(error = %e, "band countries not reported");
    }
}
