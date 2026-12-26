//! Response types of the `billing` API (snake_case JSON).

use serde::Serialize;
use shared_entities::entitlements::{Entitlements, PlanId};

use crate::domain::usecases::current_plan::PlanSummary;

#[derive(Serialize)]
pub struct ErrorBody<'a> {
    pub code: &'a str,
}

#[derive(Serialize)]
pub struct TrialBody {
    pub plan: PlanId,
    pub started_at: i64,
    pub ends_at: i64,
    pub days_left: i64,
}

#[derive(Serialize)]
pub struct UsageBody {
    pub period: String,
    pub wabas: u64,
    pub phone_numbers: u64,
    /// USD (Estimated Spend this month).
    pub monitored_spend_usd: f64,
    pub llm_lints: u64,
    pub members: u64,
}

#[derive(Serialize)]
pub struct OverLimitBody {
    pub wabas: bool,
    pub phone_numbers: bool,
    pub monitored_spend_usd: bool,
    pub llm_lints_per_month: bool,
    pub members: bool,
}

/// `GET /billing` and the internal read.
#[derive(Serialize)]
pub struct PlanResponse {
    pub workspace_id: String,
    pub plan: PlanId,
    pub base_plan: PlanId,
    pub trial: Option<TrialBody>,
    pub trial_ended_at: Option<i64>,
    pub entitlements: Entitlements,
    pub usage: UsageBody,
    pub over_limit: OverLimitBody,
    pub any_over_limit: bool,
}

impl From<PlanSummary> for PlanResponse {
    fn from(s: PlanSummary) -> Self {
        let o = s.over_limit;
        PlanResponse {
            workspace_id: s.workspace_id,
            plan: s.plan,
            base_plan: s.base_plan,
            trial: s.trial.map(|t| TrialBody {
                plan: t.plan,
                started_at: t.started_at,
                ends_at: t.ends_at,
                days_left: s.trial_days_left,
            }),
            trial_ended_at: s.trial_ended_at,
            entitlements: s.entitlements,
            usage: UsageBody {
                period: s.usage.period,
                wabas: s.usage.wabas,
                phone_numbers: s.usage.phone_numbers,
                monitored_spend_usd: s.usage.monitored_spend_usd_micros as f64 / 1_000_000.0,
                llm_lints: s.usage.llm_lints,
                members: s.usage.members,
            },
            any_over_limit: o.any(),
            over_limit: OverLimitBody {
                wabas: o.wabas,
                phone_numbers: o.phone_numbers,
                monitored_spend_usd: o.monitored_spend_usd,
                llm_lints_per_month: o.llm_lints_per_month,
                members: o.members,
            },
        }
    }
}
