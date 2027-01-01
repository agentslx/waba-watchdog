//! Daily Budgets (ticket 32): CRUD values, evaluation after each spend
//! counter write, once-per-day threshold markers and signal publication.
//!
//! - The Workspace Budget caps the total Workspace spend of the local day
//!   and is evaluated on every spend write. A WABA Budget set for the
//!   writing WABA is evaluated too, against that WABA's own spend.
//! - The day is the Workspace's local date at write time.
//! - Total spend for the day is converted into the Workspace Currency with
//!   the daily FX rates; a row without a rate stays in its original
//!   currency and is marked (`conversion_missing`) in the Alert context.
//! - Warning (default 80%) and Exceeded (default 100%) percentages come
//!   from the Alert Thresholds (Workspace override > admin default > code
//!   default). Each fires at most once per local day and scope.

use std::collections::HashMap;

use shared_entities::budget::{
    BudgetScope, BudgetThresholdLevel, BudgetThresholdReached, MAX_PERCENT, MIN_PERCENT,
};

use crate::domain::entities::budget::{Budget, MAX_BUDGET_MICROS};
use crate::domain::repositories::{
    BudgetRepository, BudgetSignalPublisher, BudgetThresholdPercentages, BudgetThresholds,
    Dimension, FxRateRepository, RepoError, SpendStore, WorkspaceInfo, WorkspaceSettingsInfo,
};
use crate::domain::usecases::bill_message::local_date;
use crate::domain::usecases::fx::{FxRateCache, convert_amount};

const DEFAULT_TIMEZONE: &str = "UTC";
const DEFAULT_CURRENCY: &str = "USD";

#[derive(Debug, thiserror::Error)]
pub enum BudgetError {
    #[error("invalid budget amount")]
    InvalidAmount,
    #[error("invalid budget scope")]
    InvalidScope,
    #[error("invalid waba id")]
    InvalidWaba,
    #[error("storage: {0}")]
    Store(#[from] RepoError),
}

/// One WABA with its optional Budget (Budget settings view).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WabaBudgetView {
    pub waba_id: String,
    pub name: Option<String>,
    pub amount_micros: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetsView {
    pub currency: String,
    pub workspace_amount_micros: Option<i64>,
    pub wabas: Vec<WabaBudgetView>,
}

fn check_amount(amount_micros: i64) -> Result<i64, BudgetError> {
    if (1..=MAX_BUDGET_MICROS).contains(&amount_micros) {
        Ok(amount_micros)
    } else {
        Err(BudgetError::InvalidAmount)
    }
}

fn valid_waba(waba_id: &str) -> bool {
    (1..=64).contains(&waba_id.len())
        && waba_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Normalizes a Budget target: Workspace has no WABA id, a WABA has one.
pub fn check_scope(
    scope: BudgetScope,
    waba_id: Option<&str>,
) -> Result<(BudgetScope, Option<String>), BudgetError> {
    match scope {
        BudgetScope::Workspace => match waba_id {
            None | Some("") => Ok((BudgetScope::Workspace, None)),
            Some(_) => Err(BudgetError::InvalidScope),
        },
        BudgetScope::Waba => match waba_id.map(str::trim) {
            Some(id) if valid_waba(id) => Ok((BudgetScope::Waba, Some(id.to_owned()))),
            _ => Err(BudgetError::InvalidWaba),
        },
    }
}

/// Sets (`amount_micros = Some`) or clears (`None`) the Budget of a scope.
/// Returns the stored Budget, or `None` when cleared.
pub async fn set_budget(
    budgets: &dyn BudgetRepository,
    workspace_id: &str,
    scope: BudgetScope,
    waba_id: Option<&str>,
    amount_micros: Option<i64>,
    updated_by: &str,
    now: i64,
) -> Result<Option<Budget>, BudgetError> {
    let (scope, waba_id) = check_scope(scope, waba_id)?;
    let Some(amount_micros) = amount_micros else {
        budgets
            .remove(workspace_id, scope, waba_id.as_deref())
            .await?;
        return Ok(None);
    };
    let amount_micros = check_amount(amount_micros)?;
    let budget = Budget {
        workspace_id: workspace_id.to_owned(),
        scope,
        waba_id,
        amount_micros,
        updated_at: now,
        updated_by: updated_by.to_owned(),
    };
    budgets.put(&budget).await?;
    Ok(Some(budget))
}

/// The Budget settings view of a Workspace: its Workspace Budget, every
/// connected WABA (with its own Budget, if any) and the Workspace Currency.
pub async fn budgets_view(
    budgets: &dyn BudgetRepository,
    workspaces: &dyn WorkspaceInfo,
    workspace_id: &str,
) -> Result<BudgetsView, RepoError> {
    let settings = workspaces
        .settings_of(workspace_id)
        .await?
        .unwrap_or(WorkspaceSettingsInfo {
            timezone: DEFAULT_TIMEZONE.to_owned(),
            currency: DEFAULT_CURRENCY.to_owned(),
        });
    let stored = budgets.all(workspace_id).await?;
    let workspace_amount_micros = stored
        .iter()
        .find(|b| b.scope == BudgetScope::Workspace)
        .map(|b| b.amount_micros);
    let mut wabas: Vec<WabaBudgetView> = workspaces
        .wabas_of(workspace_id)
        .await?
        .into_iter()
        .map(|w| WabaBudgetView {
            amount_micros: stored
                .iter()
                .find(|b| {
                    b.scope == BudgetScope::Waba && b.waba_id.as_deref() == Some(w.waba_id.as_str())
                })
                .map(|b| b.amount_micros),
            waba_id: w.waba_id,
            name: w.name,
        })
        .collect();
    // A stored WABA Budget whose WABA is no longer connected stays visible
    // (so the user can remove it).
    for b in &stored {
        if b.scope == BudgetScope::Waba
            && let Some(waba_id) = b.waba_id.as_deref()
            && !wabas.iter().any(|w| w.waba_id == waba_id)
        {
            wabas.push(WabaBudgetView {
                waba_id: waba_id.to_owned(),
                name: None,
                amount_micros: Some(b.amount_micros),
            });
        }
    }
    wabas.sort_by(|a, b| a.waba_id.cmp(&b.waba_id));
    Ok(BudgetsView {
        currency: settings.currency,
        workspace_amount_micros,
        wabas,
    })
}

/// Everything Budget evaluation needs after a spend counter write.
pub struct BudgetDeps<'a> {
    pub budgets: &'a dyn BudgetRepository,
    pub spend: &'a dyn SpendStore,
    pub fx: &'a dyn FxRateRepository,
    pub thresholds: &'a dyn BudgetThresholds,
    pub workspaces: &'a dyn WorkspaceInfo,
    pub signals: &'a dyn BudgetSignalPublisher,
}

/// Valid threshold percentages (clamped only as a guard against corrupt
/// adapters; the Alert Thresholds already validate their own values).
fn valid_percent(value: i64, fallback: i64) -> i64 {
    if (MIN_PERCENT..=MAX_PERCENT).contains(&value) {
        value
    } else {
        fallback
    }
}

/// One Budget scope to check after a spend counter write.
struct ScopedBudget {
    scope: BudgetScope,
    /// `Some` for a WABA Budget.
    waba_id: Option<String>,
    budget_micros: i64,
    /// The scope's spend of the day, per currency.
    rows: Vec<(String, i64)>,
}

/// Evaluates the Workspace-local today's Budgets after a spend counter write
/// of `waba_id`. The Workspace Budget is a cap on the total Workspace
/// spend and is checked on every write; a WABA Budget set for the writing
/// WABA is checked too, against that WABA's own spend. Publishes the
/// threshold signals that newly fire and writes their once-per-day
/// markers.
pub async fn evaluate_after_spend(
    deps: &BudgetDeps<'_>,
    workspace_id: &str,
    waba_id: &str,
    now: i64,
) -> Result<(), RepoError> {
    let settings =
        deps.workspaces
            .settings_of(workspace_id)
            .await?
            .unwrap_or(WorkspaceSettingsInfo {
                timezone: DEFAULT_TIMEZONE.to_owned(),
                currency: DEFAULT_CURRENCY.to_owned(),
            });
    let date = local_date(now, &settings.timezone)
        .or_else(|_| local_date(now, DEFAULT_TIMEZONE))
        .expect("UTC is a valid time zone");
    let budgets = deps.budgets.all(workspace_id).await?;
    let waba_budget = budgets
        .iter()
        .find(|b| b.scope == BudgetScope::Waba && b.waba_id.as_deref() == Some(waba_id));
    let workspace_budget = budgets.iter().find(|b| b.scope == BudgetScope::Workspace);
    if waba_budget.is_none() && workspace_budget.is_none() {
        return Ok(());
    }
    let percentages = validate_percentages(deps.thresholds.percentages(workspace_id).await?);
    let mut fx_cache: FxRateCache = HashMap::new();

    if let Some(b) = waba_budget {
        let rows = deps
            .spend
            .breakdown(workspace_id, &date, Dimension::Waba)
            .await?
            .into_iter()
            .filter(|r| r.value == waba_id)
            .map(|r| (r.currency, r.micros))
            .collect();
        fire_thresholds(
            deps,
            workspace_id,
            &settings,
            &date,
            &percentages,
            &mut fx_cache,
            &ScopedBudget {
                scope: BudgetScope::Waba,
                waba_id: Some(waba_id.to_owned()),
                budget_micros: b.amount_micros,
                rows,
            },
            now,
        )
        .await?;
    }
    if let Some(b) = workspace_budget {
        // `day_totals(from, to)` only returns rows dated inside the range,
        // so a `(date, date)` query is exactly that day (no extra filter).
        let rows = deps
            .spend
            .day_totals(workspace_id, &date, &date)
            .await?
            .into_iter()
            .map(|r| (r.currency, r.micros))
            .collect();
        fire_thresholds(
            deps,
            workspace_id,
            &settings,
            &date,
            &percentages,
            &mut fx_cache,
            &ScopedBudget {
                scope: BudgetScope::Workspace,
                waba_id: None,
                budget_micros: b.amount_micros,
                rows,
            },
            now,
        )
        .await?;
    }
    Ok(())
}

/// Converts one scope's day rows into the Workspace Currency and fires
/// every threshold that is newly reached, once per local day and scope.
#[allow(clippy::too_many_arguments)] // the evaluation seam passes every input explicitly
async fn fire_thresholds(
    deps: &BudgetDeps<'_>,
    workspace_id: &str,
    settings: &WorkspaceSettingsInfo,
    date: &str,
    percentages: &BudgetThresholdPercentages,
    fx_cache: &mut FxRateCache,
    budget: &ScopedBudget,
    now: i64,
) -> Result<(), RepoError> {
    let mut spent: i128 = 0;
    let mut conversion_missing = false;
    for (currency, micros) in &budget.rows {
        let converted = convert_amount(
            deps.fx,
            fx_cache,
            &settings.currency,
            date,
            currency,
            *micros,
        )
        .await?;
        if !converted.converted && !currency.eq_ignore_ascii_case(&settings.currency) {
            conversion_missing = true;
        }
        spent = spent.saturating_add(i128::from(converted.micros));
    }
    let spent_micros = i64::try_from(spent).unwrap_or(i64::MAX);

    for (level, percent) in [
        (BudgetThresholdLevel::Warning, percentages.warning),
        (BudgetThresholdLevel::Exceeded, percentages.exceeded),
    ] {
        let reached = i128::from(spent_micros) * 100
            >= i128::from(budget.budget_micros) * i128::from(percent);
        if !reached {
            continue;
        }
        if deps
            .budgets
            .fired(
                workspace_id,
                date,
                budget.scope,
                budget.waba_id.as_deref(),
                level,
            )
            .await?
        {
            continue;
        }
        let signal = BudgetThresholdReached {
            workspace_id: workspace_id.to_owned(),
            local_date: date.to_owned(),
            scope: budget.scope,
            waba_id: budget.waba_id.clone(),
            threshold: level,
            threshold_percent: percent,
            budget_currency: settings.currency.clone(),
            budget_micros: budget.budget_micros,
            spent_micros,
            conversion_missing,
            detected_at: now,
        };
        deps.signals.publish(&signal).await?;
        deps.budgets
            .mark_fired(
                workspace_id,
                date,
                budget.scope,
                budget.waba_id.as_deref(),
                level,
                percent,
                now,
            )
            .await?;
    }
    Ok(())
}

fn validate_percentages(p: BudgetThresholdPercentages) -> BudgetThresholdPercentages {
    use shared_entities::budget::{DEFAULT_EXCEEDED_PERCENT, DEFAULT_WARNING_PERCENT};
    BudgetThresholdPercentages {
        warning: valid_percent(p.warning, DEFAULT_WARNING_PERCENT),
        exceeded: valid_percent(p.exceeded, DEFAULT_EXCEEDED_PERCENT),
    }
}
