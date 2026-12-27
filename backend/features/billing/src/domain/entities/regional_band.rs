//! Regional Bands (ticket 34): list prices (band A) and 30% / 50% off
//! (bands B, C), chosen by the countries of the Workspace's monitored Phone
//! Numbers. Must equal `@waba/plans` (`tests/catalog.rs`).
//!
//! Rule ([`band_for`]): the band with the smallest discount among the
//! monitored numbers. A number whose country is unknown, a country not
//! listed below, or no monitored number at all gives band A. So adding a
//! number from a cheaper country never lowers the price, and nobody gets a
//! discount before connecting a WABA.
//!
//! Prices: monthly = list monthly less the band's percent, rounded to whole
//! dollars (half up); annual = 10 regional months. No Plan is sold monthly
//! under [`MIN_MONTHLY_USD`] (payment fees), so those are annual-only.
//! Agency's per-WABA prices get the same discount (they are not Plans, so
//! the minimum does not apply to them).

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::PlanId;

use crate::domain::entities::subscription::Cycle;

/// No Plan is sold monthly below this (USD).
pub const MIN_MONTHLY_USD: u32 = 15;
/// Annual billing = 12 months for the price of 10.
pub const ANNUAL_MONTHS_PAID: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Band {
    A,
    B,
    C,
}

const B_COUNTRIES: &[&str] = &[
    "BR", "MX", "CL", "TR", "MY", "TH", "ZA", "JO", "LB", "IQ", "PS", "CR", "PA", "UY", "DO", "KZ",
];
const C_COUNTRIES: &[&str] = &[
    "IN", "ID", "VN", "PH", "PK", "BD", "EG", "NG", "CO", "PE", "AR", "LK", "NP", "KE", "GH", "MA",
    "DZ", "TN", "EC", "BO", "PY", "GT", "HN", "SV", "NI", "KH", "UZ", "ET", "TZ", "UG",
];

impl Band {
    /// Smallest discount first.
    pub const ALL: [Band; 3] = [Band::A, Band::B, Band::C];

    pub fn as_str(self) -> &'static str {
        match self {
            Band::A => "A",
            Band::B => "B",
            Band::C => "C",
        }
    }

    /// Whole percent off the list prices.
    pub fn percent_off(self) -> u32 {
        match self {
            Band::A => 0,
            Band::B => 30,
            Band::C => 50,
        }
    }

    /// ISO 3166-1 alpha-2 countries of the band (band A: every other one).
    pub fn countries(self) -> &'static [&'static str] {
        match self {
            Band::A => &[],
            Band::B => B_COUNTRIES,
            Band::C => C_COUNTRIES,
        }
    }

    /// Payment provider price band (`PADDLE_PRICE_IDS` key suffix); `None`
    /// = list prices.
    pub fn price_band(self) -> Option<&'static str> {
        match self {
            Band::A => None,
            Band::B => Some("b"),
            Band::C => Some("c"),
        }
    }

    /// A whole-dollar list amount in this band (half up).
    pub fn amount(self, list_usd: u32) -> u32 {
        (list_usd * (100 - self.percent_off()) + 50) / 100
    }
}

/// Band of one country code (case-insensitive); unlisted = A.
pub fn band_of_country(code: &str) -> Band {
    let code = code.trim().to_ascii_uppercase();
    Band::ALL
        .into_iter()
        .find(|b| b.countries().contains(&code.as_str()))
        .unwrap_or(Band::A)
}

/// Band of a Workspace from the countries of its monitored Phone Numbers
/// and the count of numbers without a known country (see module docs).
pub fn band_for(countries: &[String], unknown_numbers: u32) -> Band {
    if unknown_numbers > 0 {
        return Band::A;
    }
    countries
        .iter()
        .map(|c| band_of_country(c))
        .min()
        .unwrap_or(Band::A)
}

/// List prices (band A, whole USD per month) of the self-serve Plans:
/// base, and Agency's extra / bulk WABA.
fn list_monthly(plan: PlanId) -> Option<(u32, Option<(u32, u32)>)> {
    match plan {
        PlanId::Starter => Some((19, None)),
        PlanId::Pro => Some((49, None)),
        PlanId::Agency => Some((149, Some((9, 6)))),
        _ => None,
    }
}

/// What a band charges for a Plan (whole USD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandPrice {
    /// `None`: not sold monthly in this band (under [`MIN_MONTHLY_USD`]).
    pub monthly: Option<u32>,
    pub annual: u32,
    /// Agency: per extra WABA per month (11th to 50th), and from the 51st.
    pub extra_waba_monthly: Option<u32>,
    pub bulk_waba_monthly: Option<u32>,
}

/// `None` for Plans not sold self-serve (Free, Scale, Enterprise).
pub fn band_price(plan: PlanId, band: Band) -> Option<BandPrice> {
    let (base, tiers) = list_monthly(plan)?;
    let monthly = band.amount(base);
    Some(BandPrice {
        monthly: (monthly >= MIN_MONTHLY_USD).then_some(monthly),
        annual: monthly * ANNUAL_MONTHS_PAID,
        extra_waba_monthly: tiers.map(|(extra, _)| band.amount(extra)),
        bulk_waba_monthly: tiers.map(|(_, bulk)| band.amount(bulk)),
    })
}

/// The Plan is sold on this cycle in this band.
pub fn offered(plan: PlanId, cycle: Cycle, band: Band) -> bool {
    band_price(plan, band).is_some_and(|p| cycle == Cycle::Annual || p.monthly.is_some())
}
