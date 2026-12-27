//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles; reads secrets). Tests build `Infra`
//! directly (`Db::memory()`, a test keyring, a `MemoryBus`, a clock).
//!
//! Env:
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.
//! - `EVENT_BUS_TOPIC_ARN`: the shared SNS topic (ADR-0003); unset:
//!   in-process bus (published events stay in memory).
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`: see `infra_auth::from_env`
//!   (`/connections` routes).
//! - `META_GRAPH_URL`: Graph API base URL with version (default
//!   `infra_meta_graph::DEFAULT_BASE_URL`); must be https when deployed.
//! - Secrets `cipher_master_keys` and `phone_hash_key` (env locally, SSM
//!   when `SSM_PREFIX` is set; `docs/runbooks/phone-hash-key.md`).

use std::sync::Arc;

use infra_cipher::Keyring;
use infra_event_bus::{EventBus, MemoryBus};
use infra_meta_graph::GraphClient;

pub use infra_db::DbConfig;

use crate::Infra;
use crate::domain::entities::recipient::PhoneHashKey;

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
    pub meta_graph_url: String,
}

/// `META_GRAPH_URL` from any variable source (tests).
pub fn meta_graph_url_in(
    var: impl Fn(&str) -> Option<String>,
    deployed: bool,
) -> Result<String, String> {
    let url = var("META_GRAPH_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| infra_meta_graph::DEFAULT_BASE_URL.to_owned());
    let https = url.starts_with("https://");
    let local = url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1");
    if https || (local && !deployed) {
        Ok(url)
    } else {
        Err(
            "META_GRAPH_URL must be an https URL (http only for localhost, not when deployed)"
                .into(),
        )
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            db: DbConfig::from_env()?,
            event_bus_topic_arn: std::env::var("EVENT_BUS_TOPIC_ARN")
                .ok()
                .filter(|v| !v.is_empty()),
            meta_graph_url: meta_graph_url_in(|k| std::env::var(k).ok(), infra_env::deployed())?,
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
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let db = config.db.connect().await?;
        Ok(Self {
            flags: Arc::new(infra_flags::Flags::new(
                db.clone(),
                shared_entities::flag_catalog::CATALOG,
            )),
            db,
            cipher: Arc::new(Keyring::parse(&keys)?),
            bus,
            phone_hash_key: Arc::new(phone_hash_key),
            clock: Arc::new(infra_clock::SystemClock),
            verifier: infra_auth::from_env().await?,
            graph: GraphClient::new(http, &config.meta_graph_url),
        })
    }
}
