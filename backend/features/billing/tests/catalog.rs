//! The backend Plan catalog must equal the app catalog (`@saas-template/plans`).
//! `frontend/shared/plans/catalog.json` is generated from the TS catalog
//! (`pnpm --filter @saas-template/plans export:catalog`; a Vitest test fails when it is
//! stale), and this test compares it with `billing::domain` (Seam 2).

use std::path::PathBuf;

use billing::domain::entities::plan::{
    AGENCY_BULK_FROM, AGENCY_INCLUDED_PROJECTS, AGENCY_MAX_PROJECTS, SELF_SERVE, TRIAL_DAYS,
    TRIAL_PLAN, catalog, self_serve,
};
use serde::Deserialize;
use shared_entities::entitlements::{Feature, Limits, PlanId};

#[derive(Deserialize)]
struct AppCatalog {
    trial_days: i64,
    trial_plan: PlanId,
    plans: Vec<AppPlan>,
}

#[derive(Deserialize)]
struct AppPlan {
    id: PlanId,
    contact_only: bool,
    limits: Limits,
    features: Vec<Feature>,
    #[serde(default)]
    extra_project: Option<ExtraProject>,
}

#[derive(Deserialize)]
struct ExtraProject {
    included: u32,
    bulk_from: u32,
    max: u32,
}

fn app_catalog() -> AppCatalog {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../frontend/shared/plans/catalog.json");
    let json =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&json).expect("catalog.json matches the shared schema")
}

#[test]
fn backend_and_app_catalogs_agree() {
    let app = app_catalog();
    assert_eq!(app.trial_days, TRIAL_DAYS);
    assert_eq!(app.trial_plan, TRIAL_PLAN);
    let ours = catalog();
    assert_eq!(
        ours.iter().map(|p| p.id).collect::<Vec<_>>(),
        app.plans.iter().map(|p| p.id).collect::<Vec<_>>(),
        "same Plans in the same order"
    );
    for (b, a) in ours.iter().zip(&app.plans) {
        assert_eq!(b.contact_only, a.contact_only, "{} contact_only", b.id);
        assert_eq!(b.entitlements.limits, a.limits, "{} limits", b.id);
        assert_eq!(b.entitlements.features, a.features, "{} features", b.id);
    }
}

#[test]
fn agency_project_tiers_agree() {
    let app = app_catalog();
    let agency = app.plans.iter().find(|p| p.id == PlanId::Agency).unwrap();
    let tiers = agency
        .extra_project
        .as_ref()
        .expect("agency has project tiers");
    assert_eq!(tiers.included, AGENCY_INCLUDED_PROJECTS);
    assert_eq!(tiers.bulk_from, AGENCY_BULK_FROM);
    assert_eq!(tiers.max, AGENCY_MAX_PROJECTS);
    assert_eq!(
        agency.limits.projects,
        shared_entities::entitlements::Limit::Count(u64::from(AGENCY_INCLUDED_PROJECTS))
    );
    let others = app.plans.iter().filter(|p| p.id != PlanId::Agency);
    assert!(others.into_iter().all(|p| p.extra_project.is_none()));
}

#[test]
fn free_keeps_the_dashboards_feature() {
    let free = catalog()
        .into_iter()
        .find(|p| p.id == PlanId::Free)
        .unwrap();
    assert!(free.entitlements.has(Feature::Dashboards));
    assert!(!free.entitlements.has(Feature::OutgoingWebhooks));
}

#[test]
fn self_serve_list_matches_the_catalog() {
    let bought: Vec<PlanId> = catalog()
        .into_iter()
        .map(|p| p.id)
        .filter(|&id| self_serve(id))
        .collect();
    assert_eq!(bought, SELF_SERVE.to_vec());
    assert_eq!(
        infra_payments::SELF_SERVE_PLANS.to_vec(),
        SELF_SERVE.iter().map(|p| p.as_str()).collect::<Vec<_>>()
    );
}
