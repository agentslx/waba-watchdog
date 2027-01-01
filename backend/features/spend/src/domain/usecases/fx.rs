//! Daily FX update and read-time conversion (ticket 30).
//!
//! - The daily job fetches today's ECB rates once (skip when the date is
//!   already stored) and stores them globally.
//! - Reads convert each spend row into the Workspace Currency when they
//!   differ, with the rate of the row's date or the latest stored rate at or
//!   before it. Without a rate the row keeps its original currency and is
//!   marked `converted: false`. Storage keeps the original currency.

use chrono::DateTime;

use crate::domain::entities::fx::{ConvertedAmount, FxRate};
use crate::domain::repositories::{FxRateRepository, FxRateSource, RepoError};

/// Schedule job name (`{"schedule": "update-fx"}`, daily).
pub const UPDATE_FX_JOB: &str = "update-fx";

/// `YYYY-MM-DD` of a Unix timestamp in UTC.
pub fn utc_date(now: i64) -> String {
    DateTime::from_timestamp(now, 0)
        .expect("Unix seconds are in range")
        .format("%Y-%m-%d")
        .to_string()
}

/// What one daily FX job run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxUpdate {
    pub date: String,
    /// `false` when the date was already stored (no source call).
    pub stored: bool,
}

/// Fetches `date`'s rates and stores them under that date. A row already
/// stored for the date skips the source call; a race at write time is fine
/// (first writer wins).
pub async fn update_daily_fx(
    rates: &dyn FxRateRepository,
    source: &dyn FxRateSource,
    date: &str,
) -> Result<FxUpdate, RepoError> {
    if rates.rate_on(date).await?.is_some() {
        return Ok(FxUpdate {
            date: date.to_owned(),
            stored: false,
        });
    }
    let fetched = source.daily(date).await?;
    let rate = FxRate {
        date: date.to_owned(),
        rates: fetched.rates,
    };
    let stored = rates.add(&rate).await?;
    Ok(FxUpdate {
        date: date.to_owned(),
        stored,
    })
}

/// Converts one money row dated `row_date` into `workspace_currency`.
pub async fn convert_amount(
    rates: &dyn FxRateRepository,
    workspace_currency: &str,
    row_date: &str,
    currency: &str,
    micros: i64,
) -> Result<ConvertedAmount, RepoError> {
    if currency.eq_ignore_ascii_case(workspace_currency) {
        return Ok(ConvertedAmount {
            currency: currency.to_owned(),
            micros,
            converted: false,
            rate_date: None,
        });
    }
    let fallback = ConvertedAmount {
        currency: currency.to_owned(),
        micros,
        converted: false,
        rate_date: None,
    };
    let Some(rate) = rates.latest_at_or_before(row_date).await? else {
        return Ok(fallback);
    };
    let Some(converted_micros) = rate.convert(micros, currency, workspace_currency) else {
        return Ok(fallback);
    };
    Ok(ConvertedAmount {
        currency: workspace_currency.trim().to_ascii_uppercase(),
        micros: converted_micros,
        converted: true,
        rate_date: Some(rate.date),
    })
}
