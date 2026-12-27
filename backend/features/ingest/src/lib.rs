//! `ingest` Lambda: receives Meta webhooks per Meta App Connection (no user
//! auth; trust comes from the verify token and `X-Hub-Signature-256`).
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
use infra_cipher::Cipher;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventBus;
use infra_health::HealthCounters;

use crate::data::repository_impl::{
    BusObservationPublisher, DbConnectionRepository, DbObservationRepository, DbPayloadRepository,
};
use crate::domain::entities::recipient::PhoneHashKey;
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly (`Db::memory()`, a test
/// keyring, a `MemoryBus`, a clock).
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub cipher: Arc<dyn Cipher>,
    /// Where new Observations are published.
    pub bus: Arc<dyn EventBus>,
    /// Keys the Recipient Hash that replaces recipient phone numbers.
    pub phone_hash_key: Arc<PhoneHashKey>,
    /// Receive and creation times (tests: `FakeClock`).
    pub clock: SharedClock,
}

impl Infra {
    /// Meta App Connections store (also used by the dev seed command).
    pub fn connections(&self) -> DbConnectionRepository {
        DbConnectionRepository::new(self.db.clone(), self.cipher.clone(), self.clock.clone())
    }
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let state = AppState {
        connections: Arc::new(infra.connections()),
        payloads: Arc::new(DbPayloadRepository::new(infra.db.clone())),
        observations: Arc::new(DbObservationRepository::new(infra.db.clone())),
        publisher: Arc::new(BusObservationPublisher::new(infra.bus.clone())),
        phone_hash_key: infra.phone_hash_key.clone(),
        health: HealthCounters::new(infra.db.clone(), infra.clock.clone()),
        clock: infra.clock.clone(),
    };
    lambda_handler::router(state)
}
