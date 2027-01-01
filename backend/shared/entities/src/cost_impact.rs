//! Cost impact of a Reclassification: Template volume × price gap (ticket
//! 38). Pure domain code shared by `templates` (Template detail, signal)
//! and `alerts` (Alert payload and texts).
//!
//! Rules:
//! - Volume is the delivered count over the last [`PERIOD_DAYS`] days when
//!   known (analytics after opt-in, else webhook statuses); otherwise the
//!   impact is unknown (`None`), never guessed.
//! - Price gap = new Category list rate minus old Category list rate of the
//!   Rate Card version effective at the detection day. A Rate Card has one
//!   row per Market; when several Markets have both rates, the impact is a
//!   range (min/max) and never a guessed single Market.
//! - The amount keeps the Rate Card currency. When a daily FX row is
//!   available it is converted to the Workspace Currency; otherwise the
//!   Rate Card currency is shown honestly.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

/// Days of Template volume counted in the impact.
pub const PERIOD_DAYS: u32 = 30;

/// Where the volume came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeSource {
    /// Meta per-template analytics (`template_analytics`, after opt-in).
    Analytics,
    /// Message status webhooks that carried a Template id.
    Webhook,
}

impl VolumeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Analytics => "analytics",
            Self::Webhook => "webhook",
        }
    }
}

/// Which fact kept the cost impact unknown (never guessed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostImpactUnknown {
    /// No Template volume: no analytics (no opt-in yet) and no delivered
    /// message statuses with the Template id.
    Volume,
    /// Volume known, but no Rate Card price gap for the Categories (no
    /// card, missing Category rates, or a currency the card does not have).
    Gap,
}

impl CostImpactUnknown {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Gap => "gap",
        }
    }
}

/// Cost impact of one Reclassification, in `currency` micros.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostImpact {
    pub period_days: u32,
    /// Delivered messages in the period.
    pub volume: i64,
    pub volume_source: VolumeSource,
    /// Currency of the amounts below (Workspace Currency when converted,
    /// else the Rate Card currency).
    pub currency: String,
    /// Per-message price gap (new - old) range, in micros.
    pub gap_min_micros: i64,
    pub gap_max_micros: i64,
    /// Volume × gap range, in micros.
    pub min_micros: i64,
    pub max_micros: i64,
    /// True when converted from the Rate Card currency.
    pub converted: bool,
    /// Date of the FX row used for the conversion, when converted.
    pub rate_date: Option<String>,
}

impl CostImpact {
    pub fn is_exact(&self) -> bool {
        self.min_micros == self.max_micros
    }
}

/// One Market row of a Rate Card version (the fields cost impact needs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateMarketSnapshot {
    pub currency: String,
    #[serde(default)]
    pub marketing: Option<i64>,
    #[serde(default)]
    pub utility: Option<i64>,
    #[serde(default)]
    pub authentication: Option<i64>,
    #[serde(default)]
    pub authentication_international: Option<i64>,
}

impl RateMarketSnapshot {
    fn rate(&self, category: &str) -> Option<i64> {
        match category.trim().to_ascii_uppercase().as_str() {
            "MARKETING" => self.marketing,
            "UTILITY" => self.utility,
            "AUTHENTICATION" => self.authentication,
            "AUTHENTICATION_INTERNATIONAL" => self.authentication_international,
            // Service is free up to the monthly tier and has no Rate Card
            // column: never guessed.
            _ => None,
        }
    }
}

/// One Rate Card version as stored in `rate_card_version` (the fields cost
/// impact needs; the data layer deserializes the same row shape).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateCardSnapshot {
    pub id: String,
    /// `YYYY-MM-DD`.
    pub effective_from: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub uploaded_at: i64,
    pub markets: Vec<RateMarketSnapshot>,
}

impl RateCardSnapshot {
    /// Same ranking as spend's `RateCardBook`: later date, upload over repo,
    /// later upload, then id.
    fn rank(&self) -> (&str, u8, i64, &str) {
        let source = if self.source == "upload" { 1 } else { 0 };
        (
            self.effective_from.as_str(),
            source,
            self.uploaded_at,
            self.id.as_str(),
        )
    }
}

/// The Rate Card version that prices a date (`YYYY-MM-DD`).
pub fn effective_card<'a>(
    cards: &'a [RateCardSnapshot],
    date: &str,
) -> Option<&'a RateCardSnapshot> {
    cards
        .iter()
        .filter(|c| c.effective_from.as_str() <= date)
        .max_by(|a, b| a.rank().cmp(&b.rank()))
}

/// `YYYY-MM-DD` of a Unix time in UTC.
pub fn utc_date(unix: i64) -> String {
    DateTime::from_timestamp(unix, 0)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The first day of the volume window ending on `at`'s UTC day.
pub fn period_start(at: i64) -> String {
    let date = DateTime::from_timestamp(at, 0)
        .map(|d| d.date_naive())
        .unwrap_or_default();
    (date - Duration::days(i64::from(PERIOD_DAYS) - 1))
        .format("%Y-%m-%d")
        .to_string()
}

/// The UTC day of `at` (`YYYY-MM-DD`).
pub fn period_end(at: i64) -> String {
    DateTime::from_timestamp(at, 0)
        .map(|d| d.date_naive().format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Price gap range for a Reclassification, in the Rate Card currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceGap {
    pub currency: String,
    pub min_micros: i64,
    pub max_micros: i64,
}

/// The gap between `to` and `from` Category list rates across the priced
/// Markets of `card`, in one currency. Markets in other currencies are left
/// out (unless they share the preferred currency). `None` when no Market
/// has both rates.
pub fn price_gap(
    card: &RateCardSnapshot,
    from_category: Option<&str>,
    to_category: &str,
    preferred_currency: Option<&str>,
) -> Option<PriceGap> {
    let from = from_category?;
    if from.trim().eq_ignore_ascii_case(to_category.trim()) {
        return None;
    }
    let rows: Vec<(&RateMarketSnapshot, i64, i64)> = card
        .markets
        .iter()
        .filter_map(|m| {
            let old = m.rate(from)?;
            let new = m.rate(to_category)?;
            Some((m, old, new))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let preferred = preferred_currency
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty());
    let mut currencies: Vec<String> = rows
        .iter()
        .map(|(m, _, _)| m.currency.trim().to_ascii_uppercase())
        .collect();
    currencies.sort();
    currencies.dedup();
    let currency = match preferred {
        Some(p) if currencies.contains(&p) => p,
        Some(_) => return None,
        None if currencies.len() == 1 => currencies[0].clone(),
        None => return None,
    };
    let mut gaps: Vec<i64> = rows
        .iter()
        .filter(|(m, _, _)| m.currency.trim().eq_ignore_ascii_case(&currency))
        .map(|(_, old, new)| new - old)
        .collect();
    gaps.sort_unstable();
    Some(PriceGap {
        currency,
        min_micros: *gaps.first()?,
        max_micros: *gaps.last()?,
    })
}

/// One daily FX row (base EUR) for conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxSnapshot {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// ISO 4217 -> units per 1 EUR (decimal strings).
    pub rates: BTreeMap<String, String>,
}

const FX_SCALE: i128 = 1_000_000_000_000;

/// Converts `micros` between two currencies via EUR. `None` when a rate is
/// missing or invalid.
pub fn convert_micros(fx: &FxSnapshot, micros: i64, from: &str, to: &str) -> Option<i64> {
    let from = from.trim().to_ascii_uppercase();
    let to = to.trim().to_ascii_uppercase();
    if from == to {
        return Some(micros);
    }
    let from_rate = scaled_rate(fx, &from)?;
    let to_rate = scaled_rate(fx, &to)?;
    let numerator = i128::from(micros).checked_mul(to_rate)?;
    let rounded = if numerator >= 0 {
        numerator.checked_add(from_rate / 2)?
    } else {
        numerator.checked_sub(from_rate / 2)?
    };
    i64::try_from(rounded / from_rate).ok()
}

fn scaled_rate(fx: &FxSnapshot, currency: &str) -> Option<i128> {
    if currency == "EUR" {
        return Some(FX_SCALE);
    }
    fx.rates.get(currency).and_then(|raw| parse_scaled(raw))
}

fn parse_scaled(raw: &str) -> Option<i128> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') || s.starts_with('+') {
        return None;
    }
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if (whole.is_empty() && frac.is_empty())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole: i128 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut value = whole.checked_mul(FX_SCALE)?;
    let digits = frac.as_bytes();
    let mut frac_value: i128 = 0;
    for b in digits.iter().take(12) {
        frac_value = frac_value * 10 + i128::from(b - b'0');
    }
    for _ in digits.len().min(12)..12 {
        frac_value *= 10;
    }
    if digits.len() > 12 && digits[12] >= b'5' {
        frac_value += 1;
    }
    value = value.checked_add(frac_value)?;
    (value > 0).then_some(value)
}

/// Builds the cost impact when the volume and a price gap are known.
/// `preferred_currency` (e.g. the WABA's Meta currency) picks the Rate Card
/// currency when the card has several; else a single common currency is
/// required. Converts to `workspace_currency` only when an FX row is given
/// and the conversion succeeds.
#[allow(clippy::too_many_arguments)]
pub fn cost_impact(
    volume: i64,
    volume_source: VolumeSource,
    period_days: u32,
    from_category: Option<&str>,
    to_category: &str,
    cards: &[RateCardSnapshot],
    at: i64,
    preferred_currency: Option<&str>,
    workspace_currency: Option<&str>,
    fx: Option<&FxSnapshot>,
) -> Option<CostImpact> {
    // `period_days`: the days of volume actually summed; partial coverage
    // is shown honestly, never the full window.
    let end = period_end(at);
    let card = effective_card(cards, &end)?;
    let gap = price_gap(card, from_category, to_category, preferred_currency)?;
    let min_micros = gap.min_micros.saturating_mul(volume);
    let max_micros = gap.max_micros.saturating_mul(volume);
    let mut currency = gap.currency;
    let mut min_out = min_micros;
    let mut max_out = max_micros;
    let mut converted = false;
    let mut rate_date = None;
    if let (Some(ws_currency), Some(fx)) = (workspace_currency, fx)
        && !ws_currency.trim().eq_ignore_ascii_case(&currency)
        && let (Some(min), Some(max)) = (
            convert_micros(fx, min_micros, &currency, ws_currency),
            convert_micros(fx, max_micros, &currency, ws_currency),
        )
    {
        currency = ws_currency.trim().to_ascii_uppercase();
        min_out = min;
        max_out = max;
        converted = true;
        rate_date = Some(fx.date.clone());
    }
    Some(CostImpact {
        period_days,
        volume,
        volume_source,
        currency,
        gap_min_micros: gap.min_micros,
        gap_max_micros: gap.max_micros,
        min_micros: min_out,
        max_micros: max_out,
        converted,
        rate_date,
    })
}

/// `YYYY-MM-DD` is a real date from 2020 on (sanity helper for tests/data).
pub fn valid_date(s: &str) -> bool {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> RateCardSnapshot {
        RateCardSnapshot {
            id: "2026-10-01".into(),
            effective_from: "2026-10-01".into(),
            source: "repo".into(),
            uploaded_at: 0,
            markets: vec![
                RateMarketSnapshot {
                    currency: "USD".into(),
                    marketing: Some(25_000),
                    utility: Some(3_400),
                    authentication: None,
                    authentication_international: None,
                },
                RateMarketSnapshot {
                    currency: "USD".into(),
                    marketing: Some(62_500),
                    utility: Some(6_800),
                    authentication: None,
                    authentication_international: None,
                },
            ],
        }
    }

    #[test]
    fn impact_is_volume_times_gap_range() {
        let impact = cost_impact(
            1_000,
            VolumeSource::Analytics,
            30,
            Some("UTILITY"),
            "MARKETING",
            &[card()],
            1_800_007_200,
            Some("USD"),
            Some("USD"),
            None,
        )
        .unwrap();
        assert_eq!(impact.gap_min_micros, 21_600);
        assert_eq!(impact.gap_max_micros, 55_700);
        assert_eq!(impact.min_micros, 21_600_000);
        assert_eq!(impact.max_micros, 55_700_000);
        assert_eq!(impact.period_days, 30);
        assert!(!impact.converted);
    }

    #[test]
    fn missing_from_category_or_rate_is_unknown() {
        assert!(
            cost_impact(
                10,
                VolumeSource::Analytics,
                30,
                None,
                "MARKETING",
                &[card()],
                1_800_007_200,
                Some("USD"),
                None,
                None,
            )
            .is_none()
        );
        assert!(
            cost_impact(
                10,
                VolumeSource::Analytics,
                30,
                Some("UTILITY"),
                "SERVICE",
                &[card()],
                1_800_007_200,
                Some("USD"),
                None,
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn converts_to_workspace_currency_when_an_fx_row_is_available() {
        let fx = FxSnapshot {
            date: "2027-01-15".into(),
            rates: [("USD".to_string(), "1.25".to_string())]
                .into_iter()
                .collect(),
        };
        let impact = cost_impact(
            1_000,
            VolumeSource::Analytics,
            30,
            Some("UTILITY"),
            "MARKETING",
            &[card()],
            1_800_007_200,
            Some("USD"),
            Some("EUR"),
            Some(&fx),
        )
        .unwrap();
        assert_eq!(impact.currency, "EUR");
        assert!(impact.converted);
        assert_eq!(impact.rate_date.as_deref(), Some("2027-01-15"));
        // 21.60 USD / 1.25 = 17.28 EUR
        assert_eq!(impact.min_micros, 17_280_000);
    }
}
