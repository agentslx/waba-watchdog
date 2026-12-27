//! Plan catalog: which Entitlements each Plan grants. Must equal the app
//! catalog (`frontend/shared/plans`, checked by `tests/catalog.rs`).
//! Source: docs/design.md section 9, docs/research/pricing-strategy.md.
//! Prices are charged by the payment provider (Paddle price ids in config)
//! and shown from `@waba/plans`; the whole-dollar amounts per Regional Band
//! live in `regional_band` (the $15 monthly minimum needs them). The Agency
//! WABA tiers here decide the WABA Entitlement and the Paddle quantities.

use shared_entities::entitlements::{Entitlements, Feature, Limit, Limits, PlanId};

/// Length of the trial every new Workspace gets (no card).
pub const TRIAL_DAYS: i64 = 14;
/// Plan granted during the trial.
pub const TRIAL_PLAN: PlanId = PlanId::Pro;
/// Plan a Workspace falls back to without a purchase.
pub const DEFAULT_PLAN: PlanId = PlanId::Free;

/// WABAs included in the Agency base price.
pub const AGENCY_INCLUDED_WABAS: u32 = 10;
/// From this WABA on, an extra WABA costs the lower bulk price.
pub const AGENCY_BULK_FROM: u32 = 51;
/// Most WABAs one self-serve Agency checkout may buy (more: contact sales).
pub const AGENCY_MAX_WABAS: u32 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanDef {
    pub id: PlanId,
    /// "Contact us" (Scale, Enterprise): no self-serve checkout.
    pub contact_only: bool,
    pub entitlements: Entitlements,
}

use Feature::*;
use Limit::{Count, Custom, Unlimited};

const FREE: &[Feature] = &[ReclassificationAlerts, QualityAlerts, Lint];
const STARTER: &[Feature] = &[
    ReclassificationAlerts,
    QualityAlerts,
    Lint,
    SpendTracking,
    BudgetAlerts,
    FrequencyCapAlerts,
    LlmLint,
    AllChannels,
];
const PRO_EXTRA: &[Feature] = &[ActionWebhook, AppealPack, BspReconciliation];
const AGENCY_EXTRA: &[Feature] = &[ClientWorkspaces, WhiteLabelReports];
const SCALE_EXTRA: &[Feature] = &[CustomRules, Sso];
const ENTERPRISE_EXTRA: &[Feature] = &[Sla];

fn features(parts: &[&[Feature]]) -> Vec<Feature> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

fn limits(
    wabas: Limit,
    phone_numbers: Limit,
    monitored_spend_usd: Limit,
    history_days: Limit,
    llm_lints_per_month: Limit,
    members: Limit,
) -> Limits {
    Limits {
        wabas,
        phone_numbers,
        monitored_spend_usd,
        history_days,
        llm_lints_per_month,
        members,
    }
}

fn plan(id: PlanId, contact_only: bool, limits: Limits, features: Vec<Feature>) -> PlanDef {
    PlanDef {
        id,
        contact_only,
        entitlements: Entitlements { limits, features },
    }
}

/// All Plans in display order.
pub fn catalog() -> Vec<PlanDef> {
    vec![
        plan(
            PlanId::Free,
            false,
            limits(Count(1), Count(1), Count(300), Count(7), Count(0), Count(1)),
            features(&[FREE]),
        ),
        plan(
            PlanId::Starter,
            false,
            limits(
                Count(1),
                Count(2),
                Count(2_000),
                Count(90),
                Count(20),
                Count(1),
            ),
            features(&[STARTER]),
        ),
        plan(
            PlanId::Pro,
            false,
            limits(
                Count(3),
                Count(10),
                Count(10_000),
                Count(365),
                Count(150),
                Count(3),
            ),
            features(&[STARTER, PRO_EXTRA]),
        ),
        plan(
            PlanId::Agency,
            false,
            limits(
                Count(10),
                Unlimited,
                Count(75_000),
                Count(365),
                Count(600),
                Count(10),
            ),
            features(&[STARTER, PRO_EXTRA, AGENCY_EXTRA]),
        ),
        plan(
            PlanId::Scale,
            true,
            limits(
                Count(10),
                Unlimited,
                Count(250_000),
                Count(730),
                Count(2_000),
                Count(25),
            ),
            features(&[STARTER, PRO_EXTRA, AGENCY_EXTRA, SCALE_EXTRA]),
        ),
        plan(
            PlanId::Enterprise,
            true,
            limits(Custom, Custom, Custom, Custom, Custom, Custom),
            features(&[
                STARTER,
                PRO_EXTRA,
                AGENCY_EXTRA,
                SCALE_EXTRA,
                ENTERPRISE_EXTRA,
            ]),
        ),
    ]
}

/// Entitlements granted by `plan`.
pub fn entitlements_of(plan: PlanId) -> Entitlements {
    catalog()
        .into_iter()
        .find(|p| p.id == plan)
        .map(|p| p.entitlements)
        .expect("every PlanId is in the catalog")
}

/// The self-serve Plans, in catalog order (see [`self_serve`]).
pub const SELF_SERVE: [PlanId; 3] = [PlanId::Starter, PlanId::Pro, PlanId::Agency];

/// Plans bought in the app (not Free, not "contact us").
pub fn self_serve(plan: PlanId) -> bool {
    plan != DEFAULT_PLAN && catalog().iter().any(|p| p.id == plan && !p.contact_only)
}
