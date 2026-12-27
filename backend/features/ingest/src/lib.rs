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
use infra_cipher::{Cipher, Keyring};
use infra_db::Db;
use infra_event_bus::{EventBus, MemoryBus};

use crate::config::{BusConfig, Config, DbConfig};
use crate::data::repository_impl::{
    BusObservationPublisher, DbConnectionRepository, DbObservationRepository, DbPayloadRepository,
};
use crate::domain::entities::recipient::PhoneHashKey;
use crate::presentation::lambda_handler::{self, AppState};

/// Infra handles the feature runs on. Tests build it directly
/// (`Db::memory()`, a test keyring, a `MemoryBus`); `main.rs` uses
/// [`Infra::from_config`].
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub cipher: Arc<dyn Cipher>,
    /// Where new Observations are published.
    pub bus: Arc<dyn EventBus>,
    /// Keys the Recipient Hash that replaces recipient phone numbers.
    pub phone_hash_key: Arc<PhoneHashKey>,
}

impl Infra {
    /// Db from config; cipher keyring from secret `cipher_master_keys`,
    /// Recipient Hash key from `phone_hash_key` (env locally, SSM when
    /// `SSM_PREFIX` is set).
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let db = match &config.db {
            DbConfig::Memory => Db::memory(),
            DbConfig::DynamoDbLocal { endpoint, table } => {
                infra_db::dynamodb::local(endpoint, table).await?
            }
            DbConfig::DynamoDb { table } => infra_db::dynamodb::from_env(table).await,
        };
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let phone_hash_key = secrets.get(infra_secrets::names::PHONE_HASH_KEY).await?;
        let phone_hash_key = PhoneHashKey::parse(&phone_hash_key)?;
        let bus: Arc<dyn EventBus> = match &config.bus {
            BusConfig::Memory => Arc::new(MemoryBus::new()),
            BusConfig::Sns { topic_arn } => {
                Arc::new(infra_event_bus::sns::SnsBus::from_env(topic_arn).await)
            }
        };
        Ok(Self {
            db,
            cipher: Arc::new(Keyring::parse(&keys)?),
            bus,
            phone_hash_key: Arc::new(phone_hash_key),
        })
    }

    /// Meta App Connections store (also used by the dev seed command).
    pub fn connections(&self) -> DbConnectionRepository {
        DbConnectionRepository::new(self.db.clone(), self.cipher.clone())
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
    };
    lambda_handler::router(state)
}
