//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles). Tests build `Infra` directly
//! (`Db::memory()`, `FakeTokenVerifier`, `MemoryBus`).
//!
//! Env:
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for `workspace.created`; unset: in-memory
//!   bus (events stay in this process).

use std::sync::Arc;

use infra_db::DbConfig;
use infra_event_bus::{EventBus, MemoryBus};

use crate::Infra;

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Config {
            db: DbConfig::from_env()?,
            event_bus_topic_arn: std::env::var("EVENT_BUS_TOPIC_ARN").ok(),
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let bus: Arc<dyn EventBus> = match &config.event_bus_topic_arn {
            Some(arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(arn).await),
            None => Arc::new(MemoryBus::new()),
        };
        let db = config.db.connect().await?;
        Ok(Infra {
            flags: Arc::new(infra_flags::Flags::new(
                db.clone(),
                shared_entities::flag_catalog::CATALOG,
            )),
            db,
            verifier: infra_auth::from_env().await?,
            bus,
            clock: Arc::new(infra_clock::SystemClock),
        })
    }
}
