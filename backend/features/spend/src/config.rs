//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles). Tests build `Infra` directly
//! (`Db::memory()`, `FakeTokenVerifier`, `FakeClock`).
//!
//! Env:
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.
//! - `FX_BASE_URL`: Frankfurter base URL (default `infra_fx::DEFAULT_BASE_URL`);
//!   must be https when deployed.
//! - `META_GRAPH_URL`: Graph API base URL with version (default
//!   `infra_meta_graph::DEFAULT_BASE_URL`).
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for `budget.threshold_reached`; unset:
//!   in-memory bus.
//! - Secret `cipher_master_keys` (opens the stored Meta tokens for
//!   `pricing_analytics` polling).

use std::sync::Arc;

use infra_cipher::Keyring;
use infra_db::DbConfig;
use infra_event_bus::{EventBus, MemoryBus};
use infra_fx::FxRates;
use infra_meta_graph::GraphClient;

use crate::Infra;

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
    pub fx_base_url: String,
    pub meta_graph_url: String,
}

/// `FX_BASE_URL` from any variable source (tests): https, or http only for
/// localhost when not deployed.
fn fx_base_url_in(var: impl Fn(&str) -> Option<String>, deployed: bool) -> Result<String, String> {
    let url = var("FX_BASE_URL")
        .map(|v| v.trim().trim_end_matches('/').to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| infra_fx::DEFAULT_BASE_URL.to_owned());
    let https = url.starts_with("https://");
    let local = url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1");
    if https || (local && !deployed) {
        Ok(url)
    } else {
        Err("FX_BASE_URL must be an https URL (http only for localhost, not when deployed)".into())
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let meta_graph_url = std::env::var("META_GRAPH_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| infra_meta_graph::DEFAULT_BASE_URL.to_owned());
        let event_bus_topic_arn = std::env::var("EVENT_BUS_TOPIC_ARN")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        Ok(Config {
            db: DbConfig::from_env()?,
            fx_base_url: fx_base_url_in(|k| std::env::var(k).ok(), infra_env::deployed())?,
            meta_graph_url,
            event_bus_topic_arn,
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let bus: Arc<dyn EventBus> = match &config.event_bus_topic_arn {
            Some(arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(arn).await),
            None => Arc::new(MemoryBus::new()),
        };
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let fx_rates: Arc<dyn FxRates> = Arc::new(infra_fx::Frankfurter::new(
            http.clone(),
            &config.fx_base_url,
        ));
        let db = config.db.connect().await?;
        Ok(Infra {
            db: db.clone(),
            verifier: infra_auth::from_env().await?,
            clock: Arc::new(infra_clock::SystemClock),
            book_cache: Default::default(),
            fx_rates,
            cipher: Arc::new(Keyring::parse(&keys)?),
            graph: GraphClient::new(http, &config.meta_graph_url),
            bus,
            flags: Arc::new(infra_flags::Flags::new(
                db.clone(),
                shared_entities::flag_catalog::CATALOG,
            )),
        })
    }
}
