//! Monthly Lint Entitlement: how many Lints a Workspace may run per
//! calendar month (UTC) and how many it ran.
//!
//! The limit comes from the local copy of billing's Entitlements
//! (`entitlements.changed`; no copy yet = Free). Billing's Plan catalog
//! has the feature `lint` (rule-based Lint, every Plan) and the monthly
//! `llm_lints_per_month` (AI Lints: the LLM review on top of the rules).
//! [`lint_limit`] and [`ai_lint_limit`] are the only places that map
//! Entitlements to these limits.

use shared_entities::entitlements::{Entitlements, Feature, Limit};

/// Monthly limit of rule-based Lints; `None` = not in the Plan.
/// No Entitlements copy yet = Free, which includes Lint.
pub fn lint_limit(entitlements: Option<&Entitlements>) -> Option<Limit> {
    match entitlements {
        None => Some(Limit::Unlimited),
        Some(e) if e.has(Feature::Lint) => Some(Limit::Unlimited),
        Some(_) => None,
    }
}

/// Monthly limit of AI Lints (`llm_lints_per_month`); `None` = not in the
/// Plan (a limit of 0). No Entitlements copy yet = Free, which has none.
pub fn ai_lint_limit(entitlements: Option<&Entitlements>) -> Option<Limit> {
    match entitlements.map(|e| e.limits.llm_lints_per_month) {
        None | Some(Limit::Count(0)) => None,
        Some(limit) => Some(limit),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintUsage {
    /// `YYYY-MM` (UTC).
    pub period: String,
    pub used: u64,
    /// `None`: the Plan has no Lint.
    pub limit: Option<Limit>,
}

impl LintUsage {
    /// Lints left this month; `None` when there is no fixed cap.
    pub fn remaining(&self) -> Option<u64> {
        match self.limit {
            None => Some(0),
            Some(Limit::Count(max)) => Some(max.saturating_sub(self.used)),
            Some(Limit::Unlimited | Limit::Custom) => None,
        }
    }

    /// Another Lint may run now.
    pub fn allows_more(&self) -> bool {
        self.remaining() != Some(0)
    }
}

/// `YYYY-MM` (UTC) of a Unix time.
pub fn month_of(unix: i64) -> String {
    let (year, month) = year_month(unix);
    format!("{year:04}-{month:02}")
}

/// Unix seconds at the start of the month after the one of `unix` (UTC).
pub fn next_month_start(unix: i64) -> i64 {
    let (year, month) = year_month(unix);
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil(y, m, 1) * 86_400
}

fn year_month(unix: i64) -> (i64, i64) {
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
