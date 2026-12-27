//! Request and response types of the `billing` API (snake_case JSON).

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::{Entitlements, PlanId};

use crate::domain::entities::overrides::Override;
use crate::domain::entities::regional_band::Band;
use crate::domain::entities::subscription::{Cycle, PaidSubscription, SubscriptionStatus};
use crate::domain::repositories::{CheckoutSession, Payer};
use crate::domain::usecases::current_plan::PlanSummary;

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

/// `GET /billing`.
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
    /// Last Subscription from the payment provider (also once canceled).
    pub subscription: Option<SubscriptionBody>,
    pub founding_offer: FoundingOfferBody,
    /// Regional Band whose prices the Workspace pays now (`A` list, `B`
    /// -30%, `C` -50%), from its monitored Phone Numbers. Only on `GET
    /// /billing` and the Plan change answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_band: Option<Band>,
}

/// Founding-member price for this Workspace.
#[derive(Serialize)]
pub struct FoundingOfferBody {
    /// An annual checkout now gets the founding price.
    pub available: bool,
    pub percent_off: u32,
    /// The Workspace holds a founding seat.
    pub member: bool,
}

#[derive(Serialize)]
pub struct SubscriptionBody {
    pub plan: PlanId,
    pub cycle: Cycle,
    pub status: SubscriptionStatus,
    /// 1, or on Agency the WABAs bought.
    pub wabas: u32,
    pub current_period_ends_at: Option<i64>,
    pub cancel_at_period_end: bool,
}

impl From<PaidSubscription> for SubscriptionBody {
    fn from(s: PaidSubscription) -> Self {
        SubscriptionBody {
            plan: s.plan,
            cycle: s.cycle,
            status: s.status,
            wabas: s.wabas,
            current_period_ends_at: s.current_period_ends_at,
            cancel_at_period_end: s.cancel_at_period_end,
        }
    }
}

/// `POST /billing/checkout`.
#[derive(Deserialize)]
pub struct CheckoutBody {
    pub plan: PlanId,
    pub cycle: Cycle,
    /// Agency only: total WABAs (default 10).
    pub wabas: Option<u32>,
    /// App locale (`en`, `pt-BR`, ...).
    pub locale: String,
    pub discount_code: Option<String>,
}

/// `POST /billing/subscription`.
#[derive(Deserialize)]
pub struct ChangePlanBody {
    pub plan: PlanId,
    pub cycle: Cycle,
    pub wabas: Option<u32>,
}

#[derive(Serialize)]
pub struct CheckoutItemBody {
    pub price_id: String,
    pub quantity: u32,
}

/// Paddle custom data, passed on unchanged by the app. `workspace_token`
/// binds the checkout to `workspace_id` (checked on every webhook).
#[derive(Serialize)]
pub struct CustomDataBody {
    pub workspace_id: String,
    pub workspace_token: String,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum CustomerBody {
    Id { id: String },
    Email { email: String },
}

/// Arguments for `Paddle.Checkout.open` (camelCased by the app).
#[derive(Serialize)]
pub struct CheckoutResponse {
    pub items: Vec<CheckoutItemBody>,
    pub custom_data: CustomDataBody,
    pub customer: CustomerBody,
    pub discount_code: Option<String>,
    /// Paddle.js `discountId` (founding-member offer); never with a code.
    pub discount_id: Option<String>,
    /// Paddle checkout language; `null` = browser default.
    pub locale: Option<String>,
    pub success_url: String,
}

impl From<CheckoutSession> for CheckoutResponse {
    fn from(c: CheckoutSession) -> Self {
        CheckoutResponse {
            items: c
                .items
                .into_iter()
                .map(|i| CheckoutItemBody {
                    price_id: i.price_id,
                    quantity: i.quantity,
                })
                .collect(),
            custom_data: CustomDataBody {
                workspace_id: c.workspace_id,
                workspace_token: c.workspace_token,
            },
            customer: match c.payer {
                Payer::CustomerId(id) => CustomerBody::Id { id },
                Payer::Email(email) => CustomerBody::Email { email },
            },
            discount_code: c.discount_code,
            discount_id: c.discount_id,
            locale: c.locale,
            success_url: c.success_url,
        }
    }
}

#[derive(Serialize)]
pub struct PortalResponse {
    pub url: String,
}

#[derive(Serialize)]
pub struct WebhookAck {
    pub status: &'static str,
}

impl PlanResponse {
    pub fn new(s: PlanSummary, band: Band) -> Self {
        PlanResponse {
            price_band: Some(band),
            ..PlanResponse::from(s)
        }
    }
}

impl From<PlanSummary> for PlanResponse {
    fn from(s: PlanSummary) -> Self {
        let o = s.over_limit;
        PlanResponse {
            price_band: None,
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
            subscription: s.subscription.map(SubscriptionBody::from),
            founding_offer: FoundingOfferBody {
                available: s.founding.available,
                percent_off: crate::domain::entities::founding::FOUNDING_PERCENT_OFF,
                member: s.founding.member,
            },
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
