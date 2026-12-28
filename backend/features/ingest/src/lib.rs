//! `ingest` Lambda: data acquisition for every Data Mode (ADR-0005).
//! - Webhook: receives Meta webhooks per Meta App Connection (no user
//!   auth; trust comes from the verify token and `X-Hub-Signature-256`).
//! - Webhook mode: owners switch a connection to Webhook mode with their
//!   own Meta app (App ID + App Secret); we subscribe the app to the WABAs.
//!   Connection health per WABA (last event, last poll, last error).
//! - Tech Provider: owners connect through Meta's Embedded Signup with the
//!   product's own Meta app (`/connections/tech-provider`); its webhooks
//!   arrive on `/webhooks/meta/tech-provider` and are routed by WABA id.
//! - Polling: owners connect WABAs with a read-only system user token
//!   (`/connections`, user auth); WABAs, Phone Numbers and Templates are
//!   discovered over the Graph API (`infra-meta-graph`). Templates are
//!   polled on a schedule ([`jobs`]) and published as Observations
//!   (`templates` owns Template state).
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod dev_seed;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_cipher::Cipher;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventBus;
use infra_health::HealthCounters;
use infra_meta_graph::GraphClient;

use crate::data::billing_impl::BusBandCountryReports;
use crate::data::coverage_impl::DbCoverageWatermarks;
use crate::data::datasources::meta_graph_datasource::GraphMetaApi;
use crate::data::feature_flags::SharedFeatureFlags;
use crate::data::health_impl::DbHealthStore;
use crate::data::quality_impl::{BusQualitySignals, DbPhoneQuality};
use crate::data::repository_impl::{
    BusObservationPublisher, DbConnectionRepository, DbObservationRepository, DbPayloadRepository,
};
use crate::data::workspace_impl::{BusCurrencySuggestions, DirectoryMemberships};
use crate::domain::entities::recipient::PhoneHashKey;
use crate::domain::entities::tech_provider::ProductApp;
use crate::presentation::connections_handler::{self, ConnectionsState};
use crate::presentation::lambda_handler::{self, AppState};
use crate::presentation::schedule_handler::{Jobs, OnQualityPush};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly (`Db::memory()`, a test
/// keyring, a `MemoryBus`, a clock, a fake verifier, a `GraphClient` on the
/// fake Meta server).
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub cipher: Arc<dyn Cipher>,
    /// Where new Observations and currency suggestions are published.
    pub bus: Arc<dyn EventBus>,
    /// Keys the Recipient Hash that replaces recipient phone numbers.
    pub phone_hash_key: Arc<PhoneHashKey>,
    /// Receive and creation times (tests: `FakeClock`).
    pub clock: SharedClock,
    /// Our access tokens on the `/connections` routes.
    pub verifier: SharedVerifier,
    /// Graph API over the shared HTTP client.
    pub graph: GraphClient,
    /// Feature flags (`waba_connections` gates `/connections`).
    pub flags: Arc<infra_flags::Flags>,
    /// The product's own Meta app (Tech Provider Data Mode); `None` when
    /// `META_APP_ID` is not set.
    pub tech_provider: Option<Arc<ProductApp>>,
}

impl Infra {
    /// Meta App Connections store (also used by the dev seed command).
    pub fn connections(&self) -> DbConnectionRepository {
        DbConnectionRepository::new(self.db.clone(), self.cipher.clone(), self.clock.clone())
    }
}

/// Scheduled jobs (Template and quality polling). Used by `main.rs` and
/// Seam-1 tests.
pub fn jobs(infra: &Infra) -> Arc<dyn infra_runtime::ScheduleHandler> {
    job_runner(infra)
}

/// SNS handler (`observation.phone_quality_update`: push refresh of the
/// WABA's Quality Ratings). Used by `main.rs` and Seam-1 tests.
pub fn events(infra: &Infra) -> Arc<dyn infra_event_bus::EventHandler> {
    Arc::new(OnQualityPush {
        jobs: job_runner(infra),
    })
}

fn job_runner(infra: &Infra) -> Arc<Jobs> {
    Arc::new(Jobs {
        quality: Arc::new(DbPhoneQuality::new(infra.db.clone())),
        quality_signals: Arc::new(BusQualitySignals::new(infra.bus.clone())),
        targets: Arc::new(infra.connections()),
        graph: Arc::new(GraphMetaApi::new(infra.graph.clone())),
        observations: Arc::new(DbObservationRepository::new(infra.db.clone())),
        publisher: Arc::new(BusObservationPublisher::new(infra.bus.clone())),
        flags: Arc::new(SharedFeatureFlags::new(infra.flags.clone())),
        health: HealthCounters::new(infra.db.clone(), infra.clock.clone()),
        signals: Arc::new(DbHealthStore::new(infra.db.clone())),
        health_reader: Arc::new(DbHealthStore::new(infra.db.clone())),
        coverage: Arc::new(DbCoverageWatermarks::new(infra.db.clone())),
        clock: infra.clock.clone(),
    })
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    // One store per router: its write memo throttles webhook health writes.
    let health = Arc::new(DbHealthStore::new(infra.db.clone()));
    let state = AppState {
        health_signals: health.clone(),
        coverage: Arc::new(DbCoverageWatermarks::new(infra.db.clone())),
        connections: Arc::new(infra.connections()),
        payloads: Arc::new(DbPayloadRepository::new(infra.db.clone())),
        observations: Arc::new(DbObservationRepository::new(infra.db.clone())),
        publisher: Arc::new(BusObservationPublisher::new(infra.bus.clone())),
        phone_hash_key: infra.phone_hash_key.clone(),
        health: HealthCounters::new(infra.db.clone(), infra.clock.clone()),
        clock: infra.clock.clone(),
        product_app: infra.tech_provider.clone(),
    };
    let connections = ConnectionsState {
        memberships: Arc::new(DirectoryMemberships::new(
            workspace::directory::Directory::new(infra.db.clone()),
        )),
        connections: Arc::new(infra.connections()),
        graph: Arc::new(GraphMetaApi::new(infra.graph.clone())),
        suggestions: Arc::new(BusCurrencySuggestions::new(infra.bus.clone())),
        band_countries: Arc::new(BusBandCountryReports::new(infra.bus.clone())),
        observations: Arc::new(DbObservationRepository::new(infra.db.clone())),
        publisher: Arc::new(BusObservationPublisher::new(infra.bus.clone())),
        flags: Arc::new(SharedFeatureFlags::new(infra.flags.clone())),
        health,
        verifier: infra.verifier.clone(),
        clock: infra.clock.clone(),
        product_app: infra.tech_provider.clone(),
    };
    lambda_handler::router(state).merge(connections_handler::router(connections))
}
