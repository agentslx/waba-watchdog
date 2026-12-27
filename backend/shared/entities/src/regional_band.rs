//! Regional Band input (ticket 34): the countries of a Workspace's
//! monitored Phone Numbers, which decide its regional prices in `billing`.
//! The product reports them (`ingest`, from the Phone Numbers it monitors);
//! `billing` keeps the newest snapshot. Never carries phone numbers.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `regional_band.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::BandCountries`]: the full current set, sent after
    /// every change of the monitored Phone Numbers. Envelope id
    /// `regional_band.countries:<workspace>:<as_of>:<hash>`; consumers keep
    /// the newest `as_of`.
    pub const BAND_COUNTRIES: &str = "regional_band.countries";
}

/// Countries of a Workspace's monitored Phone Numbers at `as_of`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BandCountries {
    pub workspace_id: String,
    /// ISO 3166-1 alpha-2, upper case, sorted, no duplicates.
    pub countries: Vec<String>,
    /// Monitored Phone Numbers whose country is not known.
    pub unknown_numbers: u32,
    /// All monitored Phone Numbers.
    pub phone_numbers: u32,
    /// Unix seconds of the snapshot.
    pub as_of: i64,
}

impl BandCountries {
    /// Snapshot from the countries of each monitored number (`None` =
    /// unknown).
    pub fn of_numbers(
        workspace_id: &str,
        numbers: impl IntoIterator<Item = Option<String>>,
        as_of: i64,
    ) -> Self {
        let (mut countries, mut unknown, mut total) = (Vec::new(), 0, 0);
        for country in numbers {
            total += 1;
            match country {
                Some(c) => countries.push(c.to_ascii_uppercase()),
                None => unknown += 1,
            }
        }
        countries.sort();
        countries.dedup();
        BandCountries {
            workspace_id: workspace_id.to_owned(),
            countries,
            unknown_numbers: unknown,
            phone_numbers: total,
            as_of,
        }
    }
}
