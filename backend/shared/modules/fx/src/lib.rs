//! Daily FX rates (base EUR) for the Workspace Currency (ticket 30).
//!
//! One trait, [`FxRates`], with the source implementations behind cargo
//! features:
//! - `frankfurter`: [`Frankfurter`], the free ECB rates API
//!   (`https://api.frankfurter.app/{date}?from=EUR`).
//! - `fake`: [`fake::FakeFx`], injectable in-memory rates for tests.
//!
//! Rates are decimal strings (`"1.0823"`), never floats. A map means "units
//! of this currency for 1 EUR"; the base EUR is implicit and not stored in
//! the map. Conversion between two non-EUR currencies crosses via EUR in the
//! `spend` domain.

use std::collections::BTreeMap;

use async_trait::async_trait;

#[cfg(feature = "fake")]
pub mod fake;
#[cfg(feature = "frankfurter")]
mod frankfurter;

#[cfg(feature = "fake")]
pub use fake::FakeFx;
#[cfg(feature = "frankfurter")]
pub use frankfurter::{DEFAULT_BASE_URL, Frankfurter};

/// Base currency of every stored rate map.
pub const BASE: &str = "EUR";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The source failed: transport, HTTP status or a rejected answer.
    #[error("FX source unavailable: {0}")]
    Unavailable(String),
    /// The source answered with a body we cannot use.
    #[error("unexpected FX answer: {0}")]
    Decode(String),
}

/// Daily rates for one date, base EUR: ISO 4217 code -> units per 1 EUR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyRates {
    /// The calendar day (`YYYY-MM-DD`) the source says the rates apply to.
    pub date: String,
    pub rates: BTreeMap<String, String>,
}

#[async_trait]
pub trait FxRates: Send + Sync {
    /// Rates for `date` (`YYYY-MM-DD`). On a day without a published rate
    /// (weekend, holiday) the source answers the latest published day with
    /// its own `date`.
    async fn daily(&self, date: &str) -> Result<DailyRates, Error>;
}
