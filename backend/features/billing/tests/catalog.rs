//! The backend Plan catalog must equal the app catalog (`@waba/plans`).
//! `frontend/shared/plans/catalog.json` is generated from the TS catalog
//! (`pnpm --filter @waba/plans export:catalog`; a Vitest test fails when it is
//! stale), and this test compares it with `billing::domain` (Seam 2).

use std::path::PathBuf;

use billing::domain::entities::plan::{
    AGENCY_BULK_FROM, AGENCY_INCLUDED_WABAS, AGENCY_MAX_WABAS, SELF_SERVE, TRIAL_DAYS, TRIAL_PLAN,
    catalog, self_serve,
};
use billing::domain::entities::regional_band::{
    ANNUAL_MONTHS_PAID, Band, MIN_MONTHLY_USD, band_price, offered,
};
use billing::domain::entities::subscription::Cycle;
use serde::Deserialize;
use shared_entities::entitlements::{Feature, Limits, PlanId};

#[derive(Deserialize)]
struct AppCatalog {
    trial_days: i64,
    trial_plan: PlanId,
    plans: Vec<AppPlan>,
    min_monthly_usd: u32,
    annual_months_paid: u32,
    regional_bands: Vec<AppBand>,
    prices: Vec<AppPrice>,
}

#[derive(Deserialize)]
struct AppBand {
    id: Band,
    percent_off: u32,
    countries: Vec<String>,
}

#[derive(Deserialize)]
struct AppPrice {
    band: Band,
    plan: PlanId,
    monthly: Option<u32>,
    annual: u32,
    #[serde(default)]
    extra_waba_monthly: Option<u32>,
    #[serde(default)]
    bulk_waba_monthly: Option<u32>,
}

#[derive(Deserialize)]
struct AppPlan {
    id: PlanId,
    contact_only: bool,
    limits: Limits,
    features: Vec<Feature>,
    #[serde(default)]
    extra_waba: Option<ExtraWaba>,
}

#[derive(Deserialize)]
struct ExtraWaba {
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
fn agency_waba_tiers_agree() {
    let app = app_catalog();
    let agency = app.plans.iter().find(|p| p.id == PlanId::Agency).unwrap();
    let tiers = agency.extra_waba.as_ref().expect("agency has WABA tiers");
    assert_eq!(tiers.included, AGENCY_INCLUDED_WABAS);
    assert_eq!(tiers.bulk_from, AGENCY_BULK_FROM);
    assert_eq!(tiers.max, AGENCY_MAX_WABAS);
    assert_eq!(
        agency.limits.wabas,
        shared_entities::entitlements::Limit::Count(u64::from(AGENCY_INCLUDED_WABAS))
    );
    let others = app.plans.iter().filter(|p| p.id != PlanId::Agency);
    assert!(others.into_iter().all(|p| p.extra_waba.is_none()));
}

#[test]
fn free_keeps_the_reclassification_alert() {
    let free = catalog()
        .into_iter()
        .find(|p| p.id == PlanId::Free)
        .unwrap();
    assert!(free.entitlements.has(Feature::ReclassificationAlerts));
    assert!(!free.entitlements.has(Feature::ActionWebhook));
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

#[test]
fn regional_bands_and_band_prices_agree() {
    let app = app_catalog();
    assert_eq!(app.min_monthly_usd, MIN_MONTHLY_USD);
    assert_eq!(app.annual_months_paid, ANNUAL_MONTHS_PAID);
    assert_eq!(
        app.regional_bands.iter().map(|b| b.id).collect::<Vec<_>>(),
        Band::ALL.to_vec()
    );
    for b in &app.regional_bands {
        assert_eq!(b.percent_off, b.id.percent_off(), "{:?} percent", b.id);
        assert_eq!(
            b.countries,
            b.id.countries().to_vec(),
            "{:?} countries",
            b.id
        );
    }
    let sold: Vec<(Band, PlanId)> = Band::ALL
        .iter()
        .flat_map(|&b| SELF_SERVE.iter().map(move |&p| (b, p)))
        .collect();
    assert_eq!(
        app.prices
            .iter()
            .map(|p| (p.band, p.plan))
            .collect::<Vec<_>>(),
        sold
    );
    for p in &app.prices {
        let ours = band_price(p.plan, p.band).expect("self-serve Plans have a price");
        let what = format!("{:?} {}", p.band, p.plan);
        assert_eq!(ours.monthly, p.monthly, "{what} monthly");
        assert_eq!(ours.annual, p.annual, "{what} annual");
        assert_eq!(
            ours.extra_waba_monthly, p.extra_waba_monthly,
            "{what} extra"
        );
        assert_eq!(ours.bulk_waba_monthly, p.bulk_waba_monthly, "{what} bulk");
        assert_eq!(
            offered(p.plan, Cycle::Monthly, p.band),
            p.monthly.is_some(),
            "{what} monthly offered"
        );
    }
}
