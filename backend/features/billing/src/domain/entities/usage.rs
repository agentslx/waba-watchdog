//! What a Workspace uses against its Entitlements, and the "over limit"
//! flags. Flags only drive upgrade prompts: nothing is ever blocked.

use shared_entities::entitlements::{Limit, Limits};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// Month of the monthly counters, `YYYY-MM` (UTC).
    pub period: String,
    pub projects: u64,
    pub integrations: u64,
    pub members: u64,
    /// Metered usage this month, USD micros.
    pub metered_usage_usd_micros: i64,
    pub ai_credits: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OverLimit {
    pub projects: bool,
    pub integrations: bool,
    pub metered_usage_usd: bool,
    pub ai_credits_per_month: bool,
    pub members: bool,
}

impl OverLimit {
    pub fn of(usage: &Usage, limits: &Limits) -> Self {
        let spend = matches!(
            limits.metered_usage_usd,
            Limit::Count(usd) if usage.metered_usage_usd_micros > (usd as i64).saturating_mul(1_000_000)
        );
        OverLimit {
            projects: limits.projects.exceeded_by(usage.projects),
            integrations: limits.integrations.exceeded_by(usage.integrations),
            metered_usage_usd: spend,
            ai_credits_per_month: limits.ai_credits_per_month.exceeded_by(usage.ai_credits),
            members: limits.members.exceeded_by(usage.members),
        }
    }

    pub fn any(&self) -> bool {
        self.projects
            || self.integrations
            || self.metered_usage_usd
            || self.ai_credits_per_month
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
