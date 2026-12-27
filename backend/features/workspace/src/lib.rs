//! `workspace` Lambda: users, Workspaces, Members and their settings.
//! SNS: `workspace.currency_suggested` sets the default Workspace Currency.
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

/// Read model for other features (admin): see `data::directory`.
pub use data::directory;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::{EventBus, EventHandler};

use crate::data::event_publisher::BusWorkspaceEvents;
use crate::data::feature_flags::SharedFeatureFlags;
use crate::data::repository_impl::DbProfileRepository;
use crate::presentation::event_handlers::OnWorkspaceEvent;
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Where `workspace.created` is published.
    pub bus: Arc<dyn EventBus>,
    /// Provisioning time (tests: `FakeClock`).
    pub clock: SharedClock,
    /// Feature flag reader (catalog `shared_entities::flag_catalog::CATALOG`).
    pub flags: Arc<infra_flags::Flags>,
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let state = AppState {
        profiles: Arc::new(DbProfileRepository::new(infra.db)),
        events: Arc::new(BusWorkspaceEvents::new(infra.bus)),
        features: Arc::new(SharedFeatureFlags::new(infra.flags)),
        verifier: infra.verifier,
        clock: infra.clock,
    };
    lambda_handler::router(state)
}

/// SNS handler: `workspace.currency_suggested` -> default Workspace Currency.
/// Used by `main.rs` and by Seam-1 tests.
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnWorkspaceEvent {
        profiles: Arc::new(DbProfileRepository::new(infra.db.clone())),
    })
}
