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

use crate::config::{Config, DbConfig};
use crate::data::repository_impl::{DbConnectionRepository, DbPayloadRepository};
use crate::presentation::lambda_handler::{self, AppState};

/// Infra handles the feature runs on. Tests build it directly
/// (`Db::memory()`, a test keyring); `main.rs` uses [`Infra::from_config`].
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub cipher: Arc<dyn Cipher>,
}

impl Infra {
    /// Db from config; cipher keyring from secret `cipher_master_keys`
    /// (env locally, SSM when `SSM_PREFIX` is set).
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
        Ok(Self {
            db,
            cipher: Arc::new(Keyring::parse(&keys)?),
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
    };
    lambda_handler::router(state)
}
