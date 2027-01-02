//! BSP invoice (ticket 39): the totals a BSP charged for one UTC month,
//! entered as a CSV or typed rows, for BSP Reconciliation against
//! Meta-Reported Spend and the Rate Card.
//!
//! CSV format (UTF-8, optional BOM, comments `#` and blank lines ignored,
//! fields may be double-quoted, at most [`MAX_INVOICE_CSV_BYTES`]):
//!
//! ```text
//! category,market,volume,amount
//! marketing,Brazil,1000,62.50
//! utility,,200,1.36
//! ```
//!
//! - Header: `category,market,volume,amount` (4 columns) or
//!   `category,volume,amount` (3 columns: no Market column).
//! - `category`: Marketing, Utility, Authentication or Service (any case).
//! - `market`: optional; empty or `*` means all Markets (a combined total).
//! - `volume`: non-negative whole number of messages.
//! - `amount`: non-negative decimal in the invoice currency, at most 6
//!   decimals, stored as micros.
//! - One row per Category and Market; a duplicate row is refused.

use chrono::NaiveDate;

use super::rate_card::{Category, fields};

/// Largest accepted invoice file (bytes).
pub const MAX_INVOICE_CSV_BYTES: usize = 128 * 1024;
/// Largest number of invoice rows (Category + Market totals) in one submission.
pub const MAX_INVOICE_ROWS: usize = 500;
/// No invoice is older than Meta's per-message pricing era.
const FIRST_YEAR: i32 = 2020;
/// Decimals an amount may have (micros).
const AMOUNT_DECIMALS: usize = 6;

/// A Category a BSP invoice can bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvoiceCategory {
    Marketing,
    Utility,
    Authentication,
    Service,
}

impl InvoiceCategory {
    /// Marketing, Utility, Authentication or Service (any case, trimmed).
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "marketing" => Self::Marketing,
            "utility" => Self::Utility,
            "authentication" => Self::Authentication,
            "service" => Self::Service,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Marketing => "marketing",
            Self::Utility => "utility",
            Self::Authentication => "authentication",
            Self::Service => "service",
        }
    }

    /// The Rate Card Category that prices this invoice Category. Service maps
    /// to Service (the Rate Card has no Service column: unpriced in the
    /// comparison, never guessed).
    pub fn rate_category(self) -> Category {
        match self {
            Self::Marketing => Category::Marketing,
            Self::Utility => Category::Utility,
            Self::Authentication => Category::Authentication,
            Self::Service => Category::Service,
        }
    }
}

/// One row of a BSP invoice: a Category with an optional Market.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceRow {
    pub category: InvoiceCategory,
    /// `None` = all Markets (a combined total).
    pub market: Option<String>,
    pub volume: i64,
    /// Charged amount in the invoice currency, in micros.
    pub amount_micros: i64,
}

/// A stored BSP invoice submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BspInvoice {
    /// Opaque, time-sortable id (`<created_at padded>-<uuid>`).
    pub id: String,
    pub workspace_id: String,
    /// UTC month `YYYY-MM`.
    pub period: String,
    /// ISO 4217 invoice currency, upper case.
    pub currency: String,
    pub rows: Vec<InvoiceRow>,
    pub created_at: i64,
    pub created_by: String,
}

/// A UTC month of an invoice: `YYYY-MM`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub value: String,
    /// First day `YYYY-MM-DD`.
    pub first_day: String,
    /// Last day `YYYY-MM-DD`.
    pub last_day: String,
    /// 00:00 UTC of the first day (Unix seconds), for the Rate Card version.
    pub starts_at: i64,
}

/// Parses a UTC month (`YYYY-MM`, 2020-01 or later).
pub fn parse_period(s: &str) -> Option<Period> {
    let s = s.trim();
    if s.len() != 7 || s.as_bytes()[4] != b'-' {
        return None;
    }
    let (year, month) = s.split_once('-')?;
    if year.len() != 4
        || !year.bytes().all(|b| b.is_ascii_digit())
        || month.len() != 2
        || !month.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    if year < FIRST_YEAR || !(1..=12).contains(&month) {
        return None;
    }
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let (next_year, next_month) = if month == 12 {
        (year.checked_add(1)?, 1)
    } else {
        (year, month + 1)
    };
    let next_first = NaiveDate::from_ymd_opt(next_year, next_month, 1)?;
    let last = next_first.pred_opt()?;
    let starts_at = first.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    Some(Period {
        value: format!("{year:04}-{month:02}"),
        first_day: first.format("%Y-%m-%d").to_string(),
        last_day: last.format("%Y-%m-%d").to_string(),
        starts_at,
    })
}

/// ISO 4217 currency code (3 ASCII letters), upper case.
pub fn normalize_currency(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic())).then(|| s.to_ascii_uppercase())
}

/// A typed invoice row before validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceRowInput {
    pub category: String,
    pub market: Option<String>,
    pub volume: i64,
    pub amount_micros: i64,
}

/// What is wrong with an invoice submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvoiceProblem {
    TooLarge,
    Header,
    Columns,
    Category,
    Market,
    Volume,
    Amount,
    DuplicateRow,
    NoRows,
    TooManyRows,
    Period,
    Currency,
}

impl InvoiceProblem {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::Header => "header",
            Self::Columns => "columns",
            Self::Category => "category",
            Self::Market => "market",
            Self::Volume => "volume",
            Self::Amount => "amount",
            Self::DuplicateRow => "duplicate_row",
            Self::NoRows => "no_rows",
            Self::TooManyRows => "too_many_rows",
            Self::Period => "period",
            Self::Currency => "currency",
        }
    }
}

/// A refused invoice: the problem and its 1-based CSV line (0 = whole
/// submission, or a typed row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("bsp invoice line {line}: {}", problem.as_str())]
pub struct InvoiceError {
    pub line: usize,
    pub problem: InvoiceProblem,
}

fn fail(line: usize, problem: InvoiceProblem) -> InvoiceError {
    InvoiceError { line, problem }
}

fn normalize_market(raw: &str) -> Result<Option<String>, ()> {
    let market = raw.trim();
    if market.is_empty() || market == "*" {
        return Ok(None);
    }
    if market.chars().count() > 80 || market.chars().any(char::is_control) {
        return Err(());
    }
    Ok(Some(market.to_owned()))
}

fn parse_volume(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 18 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

/// Non-negative decimal (`62.50`) with at most 6 decimals -> micros.
fn parse_amount_micros(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') || s.starts_with('+') {
        return None;
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s, ""),
    };
    if whole.is_empty()
        || whole.len() > 12
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || frac.len() > AMOUNT_DECIMALS
        || (s.contains('.') && frac.is_empty())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let frac: i64 = format!("{frac:0<AMOUNT_DECIMALS$}").parse().ok()?;
    let micros = whole.checked_mul(1_000_000)?.checked_add(frac)?;
    Some(micros)
}

fn duplicate(rows: &[InvoiceRow], category: InvoiceCategory, market: &Option<String>) -> bool {
    rows.iter().any(|r| {
        r.category == category
            && match (&r.market, market) {
                (None, None) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            }
    })
}

/// Reads an invoice CSV (format in the module docs). All or nothing.
pub fn parse_invoice_csv(text: &str) -> Result<Vec<InvoiceRow>, InvoiceError> {
    if text.len() > MAX_INVOICE_CSV_BYTES {
        return Err(fail(0, InvoiceProblem::TooLarge));
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim_end_matches('\r')))
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'));

    let (header_line, header) = lines.next().ok_or(fail(1, InvoiceProblem::Header))?;
    let header = fields(header).ok_or(fail(header_line, InvoiceProblem::Header))?;
    let header: Vec<String> = header
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let has_market = match header
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["category", "market", "volume", "amount"] => true,
        ["category", "volume", "amount"] => false,
        _ => return Err(fail(header_line, InvoiceProblem::Header)),
    };
    let width = if has_market { 4 } else { 3 };

    let mut rows: Vec<InvoiceRow> = Vec::new();
    for (line, raw) in lines {
        let f = fields(raw).ok_or(fail(line, InvoiceProblem::Columns))?;
        if f.len() != width {
            return Err(fail(line, InvoiceProblem::Columns));
        }
        if rows.len() == MAX_INVOICE_ROWS {
            return Err(fail(line, InvoiceProblem::TooManyRows));
        }
        let category = InvoiceCategory::parse(&f[0]).ok_or(fail(line, InvoiceProblem::Category))?;
        let market_slot = if has_market {
            Some(f[1].as_str())
        } else {
            None
        };
        let market = match market_slot {
            Some(raw) => normalize_market(raw).map_err(|()| fail(line, InvoiceProblem::Market))?,
            None => None,
        };
        let volume_raw = if has_market { &f[2] } else { &f[1] };
        let amount_raw = if has_market { &f[3] } else { &f[2] };
        let volume = parse_volume(volume_raw).ok_or(fail(line, InvoiceProblem::Volume))?;
        let amount_micros =
            parse_amount_micros(amount_raw).ok_or(fail(line, InvoiceProblem::Amount))?;
        if duplicate(&rows, category, &market) {
            return Err(fail(line, InvoiceProblem::DuplicateRow));
        }
        rows.push(InvoiceRow {
            category,
            market,
            volume,
            amount_micros,
        });
    }
    if rows.is_empty() {
        return Err(fail(header_line, InvoiceProblem::NoRows));
    }
    Ok(rows)
}

/// Validates typed invoice rows (same rules as a CSV row; line 0 in errors).
pub fn validate_typed_rows(input: &[InvoiceRowInput]) -> Result<Vec<InvoiceRow>, InvoiceError> {
    if input.is_empty() {
        return Err(fail(0, InvoiceProblem::NoRows));
    }
    if input.len() > MAX_INVOICE_ROWS {
        return Err(fail(0, InvoiceProblem::TooManyRows));
    }
    let mut rows: Vec<InvoiceRow> = Vec::with_capacity(input.len());
    for raw in input {
        let category =
            InvoiceCategory::parse(&raw.category).ok_or(fail(0, InvoiceProblem::Category))?;
        let market = normalize_market(raw.market.as_deref().unwrap_or(""))
            .map_err(|()| fail(0, InvoiceProblem::Market))?;
        if raw.volume < 0 {
            return Err(fail(0, InvoiceProblem::Volume));
        }
        if raw.amount_micros < 0 {
            return Err(fail(0, InvoiceProblem::Amount));
        }
        if duplicate(&rows, category, &market) {
            return Err(fail(0, InvoiceProblem::DuplicateRow));
        }
        rows.push(InvoiceRow {
            category,
            market,
            volume: raw.volume,
            amount_micros: raw.amount_micros,
        });
    }
    Ok(rows)
}
