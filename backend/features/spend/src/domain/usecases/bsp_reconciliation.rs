//! BSP Reconciliation (ticket 39): store a BSP invoice submission and
//! compare each row against Meta-Reported Spend and the Rate Card.
//!
//! - Meta-Reported Spend: volume always; cost when Meta returned it. Meta
//!   slices stored per Category and Market are matched to the invoice row.
//!   Meta's `authentication_international` Category is folded into the
//!   invoice's Authentication slice (volume and cost together). Missing cost
//!   is an honest `cost_not_returned`; no matching slice is `no_data`.
//! - Rate Card: volume x list rate of the Market and Category in the version
//!   effective at the start of the invoice period (UTC month). Unknown
//!   Market, missing rate (including Service, which has no Rate Card column)
//!   and no Rate Card version are honest unpriced states.
//! - Currencies: amounts are converted into the invoice currency with the
//!   daily FX rate of the period's last day (or the latest earlier one).
//!   Without a rate the amount stays in its original currency and the gap is
//!   not computed (never guessed).
//! - Gaps are `invoice - reference`, as micros and as a fraction of the
//!   reference (for example `0.12` = 12 percent more than Meta).

use std::collections::BTreeMap;

use super::super::entities::bsp_invoice::{
    BspInvoice, InvoiceCategory, InvoiceRow, Period, parse_period,
};
use super::super::entities::fx::FxRate;
use super::super::entities::meta_spend::MetaReportedDay;
use super::super::entities::rate_card::RateCardBook;
use crate::domain::repositories::{
    BspInvoiceRepository, FxRateRepository, PricingStore, RepoError,
};

/// A new invoice submission (rows already validated).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewInvoice {
    pub workspace_id: String,
    pub period: String,
    pub currency: String,
    pub rows: Vec<InvoiceRow>,
    pub created_by: String,
}

/// Stores an invoice submission with who/when. The id is opaque and sorts
/// by submission time, so the latest submission is one reverse query.
pub async fn submit_invoice(
    repo: &dyn BspInvoiceRepository,
    new: NewInvoice,
    now: i64,
) -> Result<BspInvoice, RepoError> {
    let invoice = BspInvoice {
        id: format!("{now:020}-{}", uuid::Uuid::new_v4().simple()),
        workspace_id: new.workspace_id,
        period: new.period,
        currency: new.currency,
        rows: new.rows,
        created_at: now,
        created_by: new.created_by,
    };
    repo.add(&invoice).await?;
    Ok(invoice)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetaComparisonState {
    /// Meta returned cost and it could be compared in one currency.
    Compared,
    /// Meta returned volume but no cost (for example a credit line).
    CostNotReturned,
    /// No Meta-Reported Spend slice for this Category and Market in the period.
    NoData,
    /// Meta cost came in several currencies without a rate to combine them.
    FxUnavailable,
}

impl MetaComparisonState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compared => "compared",
            Self::CostNotReturned => "cost_not_returned",
            Self::NoData => "no_data",
            Self::FxUnavailable => "fx_unavailable",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetaComparison {
    pub state: MetaComparisonState,
    pub volume: Option<i64>,
    pub volume_gap: Option<i64>,
    pub cost_micros: Option<i64>,
    pub currency: Option<String>,
    pub converted: bool,
    pub rate_date: Option<String>,
    pub gap_micros: Option<i64>,
    pub gap_percent: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateCardComparisonState {
    Estimated,
    UnknownMarket,
    NoRate,
    NoRateCard,
    /// The list rate exists, but rate x volume overflows and cannot be priced.
    Overflow,
}

impl RateCardComparisonState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Estimated => "estimated",
            Self::UnknownMarket => "unknown_market",
            Self::NoRate => "no_rate",
            Self::NoRateCard => "no_rate_card",
            Self::Overflow => "overflow",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RateCardComparison {
    pub state: RateCardComparisonState,
    pub rate_micros: Option<i64>,
    pub rate_currency: Option<String>,
    pub estimate_micros: Option<i64>,
    pub currency: Option<String>,
    pub converted: bool,
    pub rate_date: Option<String>,
    pub gap_micros: Option<i64>,
    pub gap_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComparisonRow {
    pub category: InvoiceCategory,
    pub market: Option<String>,
    pub volume: i64,
    pub bsp_amount_micros: i64,
    pub meta: MetaComparison,
    pub rate_card: RateCardComparison,
}

/// Everything the comparison reads.
pub struct CompareDeps<'a> {
    pub pricing: &'a dyn PricingStore,
    pub fx: &'a dyn FxRateRepository,
}

/// Compares every invoice row of `invoice` against the Workspace's stored
/// Meta-Reported Spend and the Rate Card version effective at the start of
/// the invoice period.
pub async fn compare_invoice(
    deps: &CompareDeps<'_>,
    book: &RateCardBook,
    invoice: &BspInvoice,
) -> Result<Vec<ComparisonRow>, RepoError> {
    let period = parse_period(&invoice.period)
        .ok_or_else(|| RepoError::Storage("bsp invoice: invalid stored period".into()))?;
    let meta_rows = deps
        .pricing
        .meta_days(&invoice.workspace_id, &period.first_day, &period.last_day)
        .await?;
    let fx_rate = deps.fx.latest_at_or_before(&period.last_day).await?;
    let fx_rate = fx_rate.as_ref();
    Ok(invoice
        .rows
        .iter()
        .map(|row| ComparisonRow {
            category: row.category,
            market: row.market.clone(),
            volume: row.volume,
            bsp_amount_micros: row.amount_micros,
            meta: compare_meta(row, &invoice.currency, &meta_rows, fx_rate),
            rate_card: compare_rate_card(book, &period, row, &invoice.currency, fx_rate),
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Converted {
    currency: String,
    micros: i64,
    converted: bool,
    rate_date: Option<String>,
}

/// Converts `micros` of `currency` into `invoice_currency` with the stored
/// daily rate. Without a rate it stays in its original currency.
fn convert(
    fx_rate: Option<&FxRate>,
    invoice_currency: &str,
    currency: &str,
    micros: i64,
) -> Converted {
    if currency.eq_ignore_ascii_case(invoice_currency) {
        return Converted {
            currency: invoice_currency.to_owned(),
            micros,
            converted: false,
            rate_date: None,
        };
    }
    let converted = fx_rate.and_then(|rate| {
        rate.convert(micros, currency, invoice_currency)
            .map(|value| (value, rate.date.clone()))
    });
    match converted {
        Some((value, rate_date)) => Converted {
            currency: invoice_currency.to_owned(),
            micros: value,
            converted: true,
            rate_date: Some(rate_date),
        },
        None => Converted {
            currency: currency.to_owned(),
            micros,
            converted: false,
            rate_date: None,
        },
    }
}

fn gap_percent(bsp_micros: i64, reference_micros: i64) -> Option<f64> {
    let gap = bsp_micros.saturating_sub(reference_micros);
    if reference_micros == 0 {
        return (gap == 0).then_some(0.0);
    }
    Some(gap as f64 / reference_micros as f64)
}

#[derive(Default)]
struct CurrencyAcc {
    volume: i64,
    cost_sum: i64,
    all_cost_returned: bool,
}

fn compare_meta(
    row: &InvoiceRow,
    invoice_currency: &str,
    meta_rows: &[MetaReportedDay],
    fx_rate: Option<&FxRate>,
) -> MetaComparison {
    let mut by_currency: BTreeMap<String, CurrencyAcc> = BTreeMap::new();
    for day in meta_rows {
        for slice in &day.breakdown {
            let category_matches = slice.category.eq_ignore_ascii_case(row.category.as_str())
                || (row.category == InvoiceCategory::Authentication
                    && slice
                        .category
                        .eq_ignore_ascii_case("authentication_international"));
            if !category_matches {
                continue;
            }
            if let Some(market) = &row.market
                && !slice.market.eq_ignore_ascii_case(market)
            {
                continue;
            }
            let acc = by_currency
                .entry(day.currency.clone())
                .or_insert_with(|| CurrencyAcc {
                    all_cost_returned: true,
                    ..CurrencyAcc::default()
                });
            acc.volume += slice.volume;
            match slice.cost_micros {
                Some(cost) => acc.cost_sum += cost,
                None => acc.all_cost_returned = false,
            }
        }
    }
    if by_currency.is_empty() {
        return MetaComparison {
            state: MetaComparisonState::NoData,
            volume: None,
            volume_gap: None,
            cost_micros: None,
            currency: None,
            converted: false,
            rate_date: None,
            gap_micros: None,
            gap_percent: None,
        };
    }
    let total_volume: i64 = by_currency.values().map(|a| a.volume).sum();
    let volume_gap = Some(row.volume - total_volume);
    if by_currency.values().any(|a| !a.all_cost_returned) {
        return MetaComparison {
            state: MetaComparisonState::CostNotReturned,
            volume: Some(total_volume),
            volume_gap,
            cost_micros: None,
            currency: None,
            converted: false,
            rate_date: None,
            gap_micros: None,
            gap_percent: None,
        };
    }
    let converted: Vec<Converted> = by_currency
        .iter()
        .map(|(currency, acc)| convert(fx_rate, invoice_currency, currency, acc.cost_sum))
        .collect();
    let same_currency = converted
        .iter()
        .all(|c| c.currency.eq_ignore_ascii_case(invoice_currency));
    if same_currency {
        let total_cost: i64 = converted.iter().map(|c| c.micros).sum();
        let any_converted = converted.iter().any(|c| c.converted);
        let rate_date = converted.iter().find_map(|c| c.rate_date.clone());
        return MetaComparison {
            state: MetaComparisonState::Compared,
            volume: Some(total_volume),
            volume_gap,
            cost_micros: Some(total_cost),
            currency: Some(invoice_currency.to_owned()),
            converted: any_converted,
            rate_date,
            gap_micros: Some(row.amount_micros.saturating_sub(total_cost)),
            gap_percent: gap_percent(row.amount_micros, total_cost),
        };
    }
    if converted.len() == 1 {
        let only = &converted[0];
        return MetaComparison {
            state: MetaComparisonState::Compared,
            volume: Some(total_volume),
            volume_gap,
            cost_micros: Some(only.micros),
            currency: Some(only.currency.clone()),
            converted: false,
            rate_date: None,
            gap_micros: None,
            gap_percent: None,
        };
    }
    MetaComparison {
        state: MetaComparisonState::FxUnavailable,
        volume: Some(total_volume),
        volume_gap,
        cost_micros: None,
        currency: None,
        converted: false,
        rate_date: None,
        gap_micros: None,
        gap_percent: None,
    }
}

fn compare_rate_card(
    book: &RateCardBook,
    period: &Period,
    row: &InvoiceRow,
    invoice_currency: &str,
    fx_rate: Option<&FxRate>,
) -> RateCardComparison {
    let empty = |state| RateCardComparison {
        state,
        rate_micros: None,
        rate_currency: None,
        estimate_micros: None,
        currency: None,
        converted: false,
        rate_date: None,
        gap_micros: None,
        gap_percent: None,
    };
    let Some(market_name) = &row.market else {
        return empty(RateCardComparisonState::UnknownMarket);
    };
    let Some(card) = book.effective_at(period.starts_at) else {
        return empty(RateCardComparisonState::NoRateCard);
    };
    let Some(market) = card
        .markets
        .iter()
        .find(|m| m.market.eq_ignore_ascii_case(market_name))
    else {
        return empty(RateCardComparisonState::UnknownMarket);
    };
    let Some(rate_micros) = market.rates.of(row.category.rate_category()) else {
        return RateCardComparison {
            state: RateCardComparisonState::NoRate,
            rate_micros: None,
            rate_currency: Some(market.currency.clone()),
            estimate_micros: None,
            currency: None,
            converted: false,
            rate_date: None,
            gap_micros: None,
            gap_percent: None,
        };
    };
    let Some(estimate) = rate_micros.checked_mul(row.volume) else {
        return RateCardComparison {
            state: RateCardComparisonState::Overflow,
            rate_micros: Some(rate_micros),
            rate_currency: Some(market.currency.clone()),
            estimate_micros: None,
            currency: None,
            converted: false,
            rate_date: None,
            gap_micros: None,
            gap_percent: None,
        };
    };
    let conv = convert(fx_rate, invoice_currency, &market.currency, estimate);
    let comparable = conv.currency.eq_ignore_ascii_case(invoice_currency);
    RateCardComparison {
        state: RateCardComparisonState::Estimated,
        rate_micros: Some(rate_micros),
        rate_currency: Some(market.currency.clone()),
        estimate_micros: Some(conv.micros),
        currency: Some(conv.currency),
        converted: conv.converted,
        rate_date: conv.rate_date,
        gap_micros: comparable.then(|| row.amount_micros.saturating_sub(conv.micros)),
        gap_percent: if comparable {
            gap_percent(row.amount_micros, conv.micros)
        } else {
            None
        },
    }
}
