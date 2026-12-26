//! Response types of the `billing` API (snake_case JSON).

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::{Entitlements, PlanId};

use crate::domain::entities::overrides::Override;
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

#[derive(Serialize)]
pub struct AdminRef {
    pub id: String,
    pub email: String,
}

#[derive(Serialize)]
pub struct OverrideBody {
    /// `plan`, `limit.<name>`, `feature.<id>`.
    pub target: String,
    pub value: serde_json::Value,
    pub reason: String,
    pub set_by: AdminRef,
    pub set_at: i64,
    pub expires_at: Option<i64>,
}

impl From<Override> for OverrideBody {
    fn from(o: Override) -> Self {
        OverrideBody {
            target: o.target.as_string(),
            value: o.value.to_json(),
            reason: o.reason,
            set_by: AdminRef {
                id: o.set_by.id,
                email: o.set_by.email,
            },
            set_at: o.set_at,
            expires_at: o.expires_at,
        }
    }
}

/// Admin view (`GET /billing/admin/workspaces/{id}` and override writes):
/// the user body plus the Plan's own Entitlements and active overrides.
#[derive(Serialize)]
pub struct AdminPlanResponse {
    #[serde(flatten)]
    pub plan: PlanResponse,
    pub plan_entitlements: Entitlements,
    pub overrides: Vec<OverrideBody>,
}

impl From<PlanSummary> for AdminPlanResponse {
    fn from(s: PlanSummary) -> Self {
        let plan_entitlements = s.plan_entitlements.clone();
        let overrides = s
            .overrides
            .iter()
            .cloned()
            .map(OverrideBody::from)
            .collect();
        AdminPlanResponse {
            plan: PlanResponse::from(s),
            plan_entitlements,
            overrides,
        }
    }
}

/// `POST /billing/admin/workspaces/{id}/overrides`. `value: null` (or
/// missing) clears the override on `target`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverrideInput {
    pub target: String,
    #[serde(default)]
    pub value: serde_json::Value,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub expires_at: Option<i64>,
}
