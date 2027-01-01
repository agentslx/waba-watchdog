//! Daily FX update and read-time conversion (ticket 30).
//!
//! - The daily job fetches today's ECB rates once (skip when the date is
//!   already stored) and stores them globally under the source's date, so a
//!   weekend/holiday answer keeps its real rate date.
//! - Reads convert each spend row into the Workspace Currency when they
//!   differ, with the rate of the row's date or the latest stored rate at or
//!   before it. Without a rate the row keeps its original currency and is
//!   marked `converted: false`. Storage keeps the original currency.

use std::collections::HashMap;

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
    /// Date the rates were stored under (the source's date when fetched).
    pub date: String,
    /// `false` when the date was already stored (no source call).
    pub stored: bool,
}

/// Per-request cache of `latest_at_or_before` lookups, keyed by row date.
pub type FxRateCache = HashMap<String, Option<FxRate>>;

/// Fetches `date`'s rates and stores them under the date the source reports
/// (weekend/holiday answers keep their real source date). A row already
/// stored for `date` skips the source call; a race at write time is fine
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
    let stored_date = fetched.date;
    let rate = FxRate {
        date: stored_date.clone(),
        rates: fetched.rates,
    };
    let stored = rates.add(&rate).await?;
    Ok(FxUpdate {
        date: stored_date,
        stored,
    })
}

/// Converts one money row dated `row_date` into `workspace_currency`. The
/// caller's `cache` keeps one lookup per distinct row date for this request.
pub async fn convert_amount(
    rates: &dyn FxRateRepository,
    cache: &mut FxRateCache,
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
    if !cache.contains_key(row_date) {
        let rate = rates.latest_at_or_before(row_date).await?;
        cache.insert(row_date.to_owned(), rate);
    }
    let Some(rate) = cache.get(row_date).and_then(|rate| rate.as_ref()) else {
        return Ok(fallback);
    };
    let Some(converted_micros) = rate.convert(micros, currency, workspace_currency) else {
        return Ok(fallback);
    };
    Ok(ConvertedAmount {
        currency: workspace_currency.trim().to_ascii_uppercase(),
        micros: converted_micros,
        converted: true,
        rate_date: Some(rate.date.clone()),
    })
}
