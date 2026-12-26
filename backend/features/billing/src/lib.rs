//! `billing` Lambda: Plans, Entitlements, the 14-day Pro trial (ticket 09);
//! Paddle checkout, Plan changes, webhooks and customer portal (ticket 10,
//! `infra-payments`); Discount Codes and the founding-member offer
//! (ticket 11).
//!
//! Layers: `presentation` (HTTP, SNS, schedule) -> `domain` (catalog, use
//! cases, ports) <- `data` (tables, bus, workspace API).
//!
//! Entry points: HTTP (`GET /billing`, checkout, Plan change, portal, Paddle
//! webhooks, internal read), SNS
//! `workspace.created`, schedule `end-expired-trials`. Publishes
//! `entitlements.changed`.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;
use crate::data::datasources::workspace_api_datasource::WorkspaceApi;
use crate::data::event_publisher::BusEntitlementsPublisher;
use crate::data::payment_gateway::ProviderGateway;
use crate::data::repository_impl::{
    DbDiscountRepository, DbFoundingRepository, DbPlanStateRepository, DbProcessedEvents,
    DbUsageRepository,
};
use crate::presentation::event_handlers::{Jobs, OnWorkspaceEvent};
use crate::presentation::lambda_handler::{self, AppState};
use crate::presentation::{admin_handler, discount_admin_handler};
use infra_health::HealthCounters;

pub use crate::presentation::event_handlers::{END_EXPIRED_OVERRIDES_JOB, END_EXPIRED_TRIALS_JOB};

/// Local port of `make dev-billing`.
pub const LOCAL_PORT: u16 = 8083;

/// The wired feature: HTTP router plus event and schedule handlers.
pub struct Billing {
    router: Router,
    state: AppState,
    health: HealthCounters,
}

impl Billing {
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// The Lambda: HTTP + SNS (`workspace.created`) + schedule.
    pub fn lambda(&self) -> infra_runtime::App {
        infra_runtime::App::new("billing", self.router())
            .local_port(LOCAL_PORT)
            .on_events(Arc::new(OnWorkspaceEvent {
                state: self.state.clone(),
            }))
            .on_schedule(Arc::new(Jobs {
                state: self.state.clone(),
                health: self.health.clone(),
            }))
    }
}

/// Composition root: wires data impls into the use cases. Used by
/// `main.rs` and by Seam-1 tests.
pub fn app(config: Config) -> Billing {
    let health = HealthCounters::new(config.db.clone(), config.clock.clone());
    let state = AppState {
        plans: Arc::new(DbPlanStateRepository::new(config.db.clone())),
        usage: Arc::new(DbUsageRepository::new(config.db.clone())),
        discounts: Arc::new(DbDiscountRepository::new(config.db.clone())),
        founding: Arc::new(DbFoundingRepository::new(config.db.clone())),
        processed: Arc::new(DbProcessedEvents::new(config.db)),
        payments: Arc::new(ProviderGateway::new(config.payments)),
        app_url: Arc::from(config.app_url),
        publisher: Arc::new(BusEntitlementsPublisher::new(config.bus)),
        directory: Arc::new(WorkspaceApi::new(config.workspace_api_url)),
        verifier: config.verifier,
        clock: config.clock,
        internal_token: config.internal_token.map(Arc::from),
    };
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST, Method::PUT])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .max_age(Duration::from_secs(600));
    Billing {
        router: lambda_handler::router(state.clone())
            .merge(admin_handler::router(state.clone()))
            .merge(discount_admin_handler::router(state.clone()))
            .layer(cors),
        health,
        state,
    }
}
