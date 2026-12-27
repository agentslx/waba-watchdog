//! `admin` Lambda: operator APIs (Workspaces, users, feature flags, audit
//! log, system health; Plan overrides are `billing` admin routes). Every route needs
//! the platform `admin` role (`role` claim of our access token, `AdminUser`). In AWS it
//! also sits behind Cloudflare Access (design.md section 2).
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventHandler;
use shared_entities::flags::FlagDef;

use crate::data::ops_impl::{SharedAudit, SharedFlags, SharedHealth};
use crate::data::plan_copy::DbPlanCopies;
use crate::data::repository_impl::WorkspaceDirectory;
use crate::presentation::event_handlers::OnEntitlementsChanged;
use crate::presentation::lambda_handler::{self, AppState};
use crate::presentation::ops_handler::{self, OpsState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Flag/audit times and health days (tests: `FakeClock`).
    pub clock: SharedClock,
    /// Known feature flags (`shared_entities::flag_catalog::CATALOG`).
    pub flag_catalog: &'static [FlagDef],
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let ops = OpsState {
        flags: Arc::new(SharedFlags::new(infra.db.clone())),
        catalog: infra.flag_catalog,
        audit: Arc::new(SharedAudit::new(infra.db.clone())),
        health: Arc::new(SharedHealth::new(infra.db.clone(), infra.clock.clone())),
        clock: infra.clock,
        verifier: infra.verifier.clone(),
    };
    let state = AppState {
        directory: Arc::new(WorkspaceDirectory::new(infra.db)),
        verifier: infra.verifier,
    };
    lambda_handler::router(state).merge(ops_handler::router(ops))
}

/// SNS handler: billing's `entitlements.changed` -> the Plan copy shown in
/// the Workspace list. Used by `main.rs` and by Seam-1 tests.
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnEntitlementsChanged {
        plans: Arc::new(DbPlanCopies::new(infra.db.clone())),
    })
}
