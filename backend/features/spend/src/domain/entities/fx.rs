//! Daily ECB FX rates (base EUR) and money conversion (ticket 30).
//!
//! A stored [`FxRate`] holds, for one date, the units of each ISO 4217
//! currency for 1 EUR (e.g. `USD -> "1.25"`). EUR is the implicit base and
//! may be absent from the map. Conversion between two non-EUR currencies
//! crosses via EUR: `amount * rate(to) / rate(from)`.

use std::collections::BTreeMap;

/// Base currency of every stored rate map.
pub const BASE_CURRENCY: &str = "EUR";
/// Fixed-point scale for rate strings: up to 12 decimal places.
const RATE_SCALE: i128 = 1_000_000_000_000;

/// Daily rates, base EUR, for one date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxRate {
    /// `YYYY-MM-DD` the rates belong to.
    pub date: String,
    /// ISO 4217 code -> units per 1 EUR, decimal strings.
    pub rates: BTreeMap<String, String>,
}

/// A money row after read-time conversion into the Workspace Currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedAmount {
    pub currency: String,
    pub micros: i64,
    /// True only when `micros` was converted from another currency.
    pub converted: bool,
    /// Date of the FX row used for the conversion.
    pub rate_date: Option<String>,
}

impl FxRate {
    /// Converts `micros` of `from` into `to` (via EUR). `None` when a needed
    /// rate is missing or invalid.
    pub fn convert(&self, micros: i64, from: &str, to: &str) -> Option<i64> {
        let from = from.trim().to_ascii_uppercase();
        let to = to.trim().to_ascii_uppercase();
        if from == to {
            return Some(micros);
        }
        let from_rate = self.scaled_rate(&from)?;
        let to_rate = self.scaled_rate(&to)?;
        let numerator = i128::from(micros).checked_mul(to_rate)?;
        let value = div_round(numerator, from_rate)?;
        i64::try_from(value).ok()
    }

    /// A rate scaled by [`RATE_SCALE`] (EUR = 1). `None` when absent or bad.
    pub fn scaled_rate(&self, currency: &str) -> Option<i128> {
        let code = currency.trim().to_ascii_uppercase();
        if code == BASE_CURRENCY {
            return Some(RATE_SCALE);
        }
        self.rates.get(&code).and_then(|raw| parse_scaled(raw))
    }
}

fn div_round(numerator: i128, denominator: i128) -> Option<i128> {
    let rounded = if numerator >= 0 {
        numerator.checked_add(denominator / 2)?
    } else {
        numerator.checked_sub(denominator / 2)?
    };
    Some(rounded / denominator)
}

fn parse_scaled(raw: &str) -> Option<i128> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') || s.starts_with('+') {
        return None;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: i128 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut value = whole.checked_mul(RATE_SCALE)?;
    let digits = frac.as_bytes();
    const SCALE_DIGITS: usize = 12;
    let mut frac_value: i128 = 0;
    for b in digits.iter().take(SCALE_DIGITS) {
        frac_value = frac_value * 10 + i128::from(b - b'0');
    }
    for _ in digits.len().min(SCALE_DIGITS)..SCALE_DIGITS {
        frac_value *= 10;
    }
    if digits.len() > SCALE_DIGITS && digits[SCALE_DIGITS] >= b'5' {
        frac_value += 1;
    }
    value = value.checked_add(frac_value)?;
    (value > 0).then_some(value)
}
