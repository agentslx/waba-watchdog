//! `billing` Lambda: Plans, Entitlements, the 14-day Pro trial (ticket 09);
//! Paddle checkout, Plan changes, webhooks and customer portal (ticket 10,
//! `infra-payments`); Discount Codes and the founding-member offer
//! (ticket 11).
//!
//! Layers: `presentation` (HTTP, SNS, schedule) -> `domain` (catalog, use
//! cases, ports) <- `data` (tables, bus, workspace API).
//!
//! Regional Bands (ticket 34): prices by the countries of the monitored
//! Phone Numbers (`regional_band.countries`, from `ingest`).
//!
//! Entry points: HTTP (`GET /billing`, checkout, Plan change, portal, Paddle
//! webhooks), SNS
//! `workspace.created`, `lint.ai_usage`, `regional_band.countries`,
//! schedule `end-expired-trials`. Publishes
//! `entitlements.changed`.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventBus;
use infra_payments::PaymentProvider;

use crate::data::checkout_binding::HmacCheckoutBinding;
use crate::data::datasources::workspace_api_datasource::WorkspaceApi;
use crate::data::event_publisher::BusEntitlementsPublisher;
use crate::data::payment_gateway::ProviderGateway;
use crate::data::repository_impl::{
    DbBandCountriesRepository, DbDiscountRepository, DbFoundingRepository, DbPlanStateRepository,
    DbProcessedEvents, DbUsageRepository,
};
use crate::domain::entities::regional_band::Band;
use crate::domain::repositories::PaymentGateway;
use crate::domain::usecases::price_band::sold_bands;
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

/// Live handles and resolved settings the feature runs on. `main.rs` builds
/// it with [`Infra::from_config`]; tests build it directly with in-memory
/// impls (wiremock for the workspace API and Paddle).
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Where `entitlements.changed` is published.
    pub bus: Arc<dyn EventBus>,
    pub clock: SharedClock,
    /// The shared outbound client (`infra_http::client`).
    pub http: infra_http::Client,
    pub workspace_api_url: String,
    /// Signs and checks the checkout's `workspace_token`.
    pub checkout_binding: Arc<HmacCheckoutBinding>,
    pub payments: Arc<dyn PaymentProvider>,
    /// App origin (no trailing slash).
    pub app_url: String,
}

/// Composition root: wires data impls into the use cases. Used by
/// `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Billing {
    let health = HealthCounters::new(infra.db.clone(), infra.clock.clone());
    let payments = Arc::new(ProviderGateway::new(infra.payments));
    // Regional Bands whose Paddle prices are configured; others pay list
    // prices (decided once per cold start).
    let bands = sold_bands(|plan, cycle, band| payments.offers(plan, cycle, band));
    for band in Band::ALL.into_iter().filter(|b| !bands.contains(b)) {
        tracing::warn!(
            band = band.as_str(),
            "regional band has no complete prices: its Workspaces pay list prices"
        );
    }
    let state = AppState {
        bands: Arc::from(bands),
        band_countries: Arc::new(DbBandCountriesRepository::new(infra.db.clone())),
        plans: Arc::new(DbPlanStateRepository::new(infra.db.clone())),
        usage: Arc::new(DbUsageRepository::new(infra.db.clone())),
        discounts: Arc::new(DbDiscountRepository::new(infra.db.clone())),
        founding: Arc::new(DbFoundingRepository::new(infra.db.clone())),
        processed: Arc::new(DbProcessedEvents::new(infra.db)),
        payments,
        app_url: Arc::from(infra.app_url),
        publisher: Arc::new(BusEntitlementsPublisher::new(infra.bus)),
        directory: Arc::new(WorkspaceApi::new(infra.workspace_api_url, infra.http)),
        verifier: infra.verifier,
        clock: infra.clock,
        binding: infra.checkout_binding,
        health: health.clone(),
    };
    Billing {
        router: lambda_handler::router(state.clone())
            .merge(admin_handler::router(state.clone()))
            .merge(discount_admin_handler::router(state.clone())),
        health,
        state,
    }
}
