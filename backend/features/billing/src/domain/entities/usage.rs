//! What a Workspace uses against its Entitlements, and the "over limit"
//! flags. Flags only drive upgrade prompts: nothing is ever blocked.

use shared_entities::entitlements::{Limit, Limits};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// Month of the monthly counters, `YYYY-MM` (UTC).
    pub period: String,
    pub wabas: u64,
    pub phone_numbers: u64,
    pub members: u64,
    /// Monitored Estimated Spend this month, USD micros.
    pub monitored_spend_usd_micros: i64,
    pub llm_lints: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverLimit {
    pub wabas: bool,
    pub phone_numbers: bool,
    pub monitored_spend_usd: bool,
    pub llm_lints_per_month: bool,
    pub members: bool,
}

impl OverLimit {
    pub fn of(usage: &Usage, limits: &Limits) -> Self {
        let spend = matches!(
            limits.monitored_spend_usd,
            Limit::Count(usd) if usage.monitored_spend_usd_micros > (usd as i64).saturating_mul(1_000_000)
        );
        OverLimit {
            wabas: limits.wabas.exceeded_by(usage.wabas),
            phone_numbers: limits.phone_numbers.exceeded_by(usage.phone_numbers),
            monitored_spend_usd: spend,
            llm_lints_per_month: limits.llm_lints_per_month.exceeded_by(usage.llm_lints),
            members: limits.members.exceeded_by(usage.members),
        }
    }

    pub fn any(&self) -> bool {
        self.wabas
            || self.phone_numbers
            || self.monitored_spend_usd
            || self.llm_lints_per_month
            || self.members
    }
}

/// `YYYY-MM` (UTC) of a Unix time.
pub fn month_of(unix: i64) -> String {
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}")
}
