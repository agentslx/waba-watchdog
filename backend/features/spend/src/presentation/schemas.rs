//! Wire types of the Rate Card admin routes. Rates are decimal strings
//! (`"0.0625"`), never floats.

use serde::{Deserialize, Serialize};

use shared_entities::budget::BudgetScope;

use crate::domain::entities::fx::ConvertedAmount;
use crate::domain::entities::rate_card::{Countries, RateCard, VersionStatus, format_micros};
use crate::domain::repositories::{BreakdownRow, DayTotal};
use crate::domain::usecases::budgets::{BudgetsView, WabaBudgetView};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadBody {
    /// `YYYY-MM-DD` (UTC day the version starts).
    pub effective_from: String,
    /// The Rate Card CSV text.
    pub csv: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Serialize)]
pub struct OperatorJson {
    pub id: String,
    pub email: String,
}

#[derive(Serialize)]
pub struct VersionJson {
    pub id: String,
    pub effective_from: String,
    /// `repo` | `upload`.
    pub source: &'static str,
    /// `active` | `scheduled` | `superseded` | `past`.
    pub status: &'static str,
    pub uploaded_at: i64,
    pub uploaded_by: Option<OperatorJson>,
    pub reason: Option<String>,
    pub markets: usize,
    /// Countries listed by name (the every-other-country Market not counted).
    pub countries: usize,
    pub currencies: Vec<String>,
}

impl VersionJson {
    pub fn new(c: &RateCard, status: VersionStatus) -> Self {
        let mut currencies: Vec<String> = c.markets.iter().map(|m| m.currency.clone()).collect();
        currencies.sort();
        currencies.dedup();
        Self {
            id: c.id.clone(),
            effective_from: c.effective_from.as_str(),
            source: c.source.as_str(),
            status: status.as_str(),
            uploaded_at: c.uploaded_at,
            uploaded_by: c.uploaded_by.as_ref().map(|o| OperatorJson {
                id: o.id.clone(),
                email: o.email.clone(),
            }),
            reason: c.reason.clone(),
            markets: c.markets.len(),
            countries: c.listed_countries(),
            currencies,
        }
    }
}

#[derive(Serialize)]
pub struct VersionList {
    pub items: Vec<VersionJson>,
}

#[derive(Serialize)]
pub struct MarketJson {
    pub market: String,
    pub countries: Vec<String>,
    pub every_other_country: bool,
    pub currency: String,
    pub marketing: Option<String>,
    pub utility: Option<String>,
    pub authentication: Option<String>,
    pub authentication_international: Option<String>,
}

#[derive(Serialize)]
pub struct VersionDetail {
    #[serde(flatten)]
    pub version: VersionJson,
    pub rates: Vec<MarketJson>,
}

impl VersionDetail {
    pub fn new(c: &RateCard, status: VersionStatus) -> Self {
        let rate = |r: Option<i64>| r.map(format_micros);
        Self {
            version: VersionJson::new(c, status),
            rates: c
                .markets
                .iter()
                .map(|m| {
                    let (countries, every_other_country) = match &m.countries {
                        Countries::Listed(l) => (l.clone(), false),
                        Countries::EveryOther => (vec![], true),
                    };
                    MarketJson {
                        market: m.market.clone(),
                        countries,
                        every_other_country,
                        currency: m.currency.clone(),
                        marketing: rate(m.rates.marketing),
                        utility: rate(m.rates.utility),
                        authentication: rate(m.rates.authentication),
                        authentication_international: rate(m.rates.authentication_international),
                    }
                })
                .collect(),
        }
    }
}

/// 400 body of a refused CSV.
#[derive(Serialize)]
pub struct CsvErrorJson {
    pub code: &'static str,
    /// 1-based line; 0 = the whole file.
    pub line: usize,
    pub problem: &'static str,
}

// ---------------------------------------------------------------------------
// User Estimated Spend API (ticket 29).
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DaysQuery {
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Deserialize)]
pub struct BreakdownQuery {
    pub date: Option<String>,
    pub dimension: Option<String>,
}

/// Amounts are micros + ISO 4217 currency (the Workspace Currency when
/// converted, else the original currency).
#[derive(Serialize)]
pub struct TotalsJson {
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
    /// `true` when converted into the Workspace Currency at read time.
    pub converted: bool,
    /// Date of the FX row used; `null` when no conversion happened.
    pub rate_date: Option<String>,
}

impl TotalsJson {
    pub fn converted(t: DayTotal, c: ConvertedAmount) -> Self {
        Self {
            currency: c.currency,
            micros: c.micros,
            messages: t.messages,
            free_messages: t.free_messages,
            unpriced_messages: t.unpriced_messages,
            converted: c.converted,
            rate_date: c.rate_date,
        }
    }

    /// A stored row in its original currency (no read-time conversion).
    pub fn unconverted(t: DayTotal) -> Self {
        Self {
            currency: t.currency,
            micros: t.micros,
            messages: t.messages,
            free_messages: t.free_messages,
            unpriced_messages: t.unpriced_messages,
            converted: false,
            rate_date: None,
        }
    }
}

#[derive(Serialize)]
pub struct TodayJson {
    pub date: String,
    pub totals: Vec<TotalsJson>,
}

#[derive(Serialize)]
pub struct DayJson {
    pub date: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
    pub converted: bool,
    pub rate_date: Option<String>,
}

impl DayJson {
    pub fn converted(t: DayTotal, c: ConvertedAmount) -> Self {
        Self {
            date: t.date,
            currency: c.currency,
            micros: c.micros,
            messages: t.messages,
            free_messages: t.free_messages,
            unpriced_messages: t.unpriced_messages,
            converted: c.converted,
            rate_date: c.rate_date,
        }
    }
}

#[derive(Serialize)]
pub struct DaysJson {
    pub days: Vec<DayJson>,
}

#[derive(Serialize)]
pub struct BreakdownRowJson {
    pub value: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
    pub converted: bool,
    pub rate_date: Option<String>,
}

impl BreakdownRowJson {
    pub fn converted(r: BreakdownRow, c: ConvertedAmount) -> Self {
        Self {
            value: r.value,
            currency: c.currency,
            micros: c.micros,
            messages: r.messages,
            free_messages: r.free_messages,
            unpriced_messages: r.unpriced_messages,
            converted: c.converted,
            rate_date: c.rate_date,
        }
    }
}

#[derive(Serialize)]
pub struct BreakdownJson {
    pub date: String,
    pub dimension: &'static str,
    pub rows: Vec<BreakdownRowJson>,
}

// ---------------------------------------------------------------------------
// Daily reconcile API (ticket 31).
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ReconcileDayJson {
    pub date: String,
    pub currency: String,
    /// `compared` | `no_meta_data` | `cost_not_returned`.
    pub state: &'static str,
    pub estimated: Option<TotalsJson>,
    pub meta: Option<MetaTotalsJson>,
    pub accuracy: Option<f64>,
    pub gap_micros: Option<i64>,
    pub volume_gap: Option<i64>,
}

#[derive(Serialize)]
pub struct MetaTotalsJson {
    pub volume: i64,
    pub cost_micros: Option<i64>,
}

#[derive(Serialize)]
pub struct ReconcileJson {
    pub days: Vec<ReconcileDayJson>,
}

impl From<crate::domain::usecases::reconcile::ReconcileDay> for ReconcileDayJson {
    fn from(d: crate::domain::usecases::reconcile::ReconcileDay) -> Self {
        Self {
            date: d.date,
            currency: d.currency,
            state: d.state.as_str(),
            estimated: d.estimated.map(TotalsJson::unconverted),
            meta: d.meta.map(|m| MetaTotalsJson {
                volume: m.volume,
                cost_micros: m.cost_micros,
            }),
            accuracy: d.accuracy,
            gap_micros: d.gap_micros,
            volume_gap: d.volume_gap,
        }
    }
}

// ---------------------------------------------------------------------------
// Daily Budgets API (ticket 32).
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetBudgetBody {
    /// `workspace` | `waba`
    pub scope: String,
    #[serde(default)]
    pub waba_id: Option<String>,
    /// Micros of the Workspace Currency; `null` removes the Budget.
    #[serde(default)]
    pub amount_micros: Option<i64>,
}

impl SetBudgetBody {
    pub fn scope(&self) -> Option<BudgetScope> {
        BudgetScope::parse(self.scope.trim())
    }
}

#[derive(Serialize)]
pub struct WabaBudgetJson {
    pub waba_id: String,
    pub name: Option<String>,
    pub budget_micros: Option<i64>,
}

impl WabaBudgetJson {
    pub fn new(w: WabaBudgetView) -> Self {
        Self {
            waba_id: w.waba_id,
            name: w.name,
            budget_micros: w.amount_micros,
        }
    }
}

#[derive(Serialize)]
pub struct BudgetsJson {
    pub currency: String,
    pub workspace_budget_micros: Option<i64>,
    pub wabas: Vec<WabaBudgetJson>,
    pub can_edit: bool,
}

impl BudgetsJson {
    pub fn new(view: BudgetsView, can_edit: bool) -> Self {
        Self {
            currency: view.currency,
            workspace_budget_micros: view.workspace_amount_micros,
            wabas: view.wabas.into_iter().map(WabaBudgetJson::new).collect(),
            can_edit,
        }
    }
}
