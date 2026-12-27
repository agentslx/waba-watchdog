//! `templates` Lambda. Lint for now (ticket 35): rule-based review of
//! Template drafts, rules per language edited by the operator, monthly
//! Lint Entitlement. Template state, Reclassification and Appeal Pack come
//! with later tickets.
//!
//! Layers: `presentation` (HTTP, SNS) -> `domain` (use cases, repository
//! traits) <- `data` (repository impls). `domain` depends on no infra crate.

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

use crate::data::repository_impl::{DbEntitlements, DbLintRules, DbLintUsage, DirectoryLookup};
use crate::presentation::admin_handler;
use crate::presentation::event_handlers::OnEntitlementsChanged;
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Lint month and rule edit times (tests: `FakeClock`).
    pub clock: SharedClock,
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let state = AppState {
        rules: Arc::new(DbLintRules::new(infra.db.clone())),
        usage: Arc::new(DbLintUsage::new(infra.db.clone())),
        entitlements: Arc::new(DbEntitlements::new(infra.db.clone())),
        workspaces: Arc::new(DirectoryLookup::new(infra.db)),
        verifier: infra.verifier,
        clock: infra.clock,
    };
    lambda_handler::router(state.clone()).merge(admin_handler::router(state))
}

/// SNS handler: billing's `entitlements.changed` -> the local Entitlements
/// copy (monthly Lint Entitlement). Used by `main.rs` and by Seam-1 tests.
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnEntitlementsChanged {
        entitlements: Arc::new(DbEntitlements::new(infra.db.clone())),
    })
}
