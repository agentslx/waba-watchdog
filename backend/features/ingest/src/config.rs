//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles; reads secrets). Tests build `Infra`
//! directly (`Db::memory()`, a test keyring, a `MemoryBus`, a clock).
//!
//! Env:
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.
//! - `EVENT_BUS_TOPIC_ARN`: the shared SNS topic (ADR-0003); unset:
//!   in-process bus (published events stay in memory).
//! - Secrets `cipher_master_keys` and `phone_hash_key` (env locally, SSM
//!   when `SSM_PREFIX` is set; `docs/runbooks/phone-hash-key.md`).

use std::sync::Arc;

use infra_cipher::Keyring;
use infra_event_bus::{EventBus, MemoryBus};

pub use infra_db::DbConfig;

use crate::Infra;
use crate::domain::entities::recipient::PhoneHashKey;

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            db: DbConfig::from_env()?,
            event_bus_topic_arn: std::env::var("EVENT_BUS_TOPIC_ARN")
                .ok()
                .filter(|v| !v.is_empty()),
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let phone_hash_key = secrets.get(infra_secrets::names::PHONE_HASH_KEY).await?;
        let phone_hash_key = PhoneHashKey::parse(&phone_hash_key)?;
        let bus: Arc<dyn EventBus> = match &config.event_bus_topic_arn {
            Some(arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(arn).await),
            None => Arc::new(MemoryBus::new()),
        };
        Ok(Self {
            db: config.db.connect().await?,
            cipher: Arc::new(Keyring::parse(&keys)?),
            bus,
            phone_hash_key: Arc::new(phone_hash_key),
            clock: Arc::new(infra_clock::SystemClock),
        })
    }
}
