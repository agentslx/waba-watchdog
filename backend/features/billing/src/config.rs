//! Runtime config, read from env in `main.rs`. Tests build it directly
//! (`Db::memory()`, `MemoryBus`, `FakeClock`, `FakeTokenVerifier`, wiremock
//! for the workspace API).
//!
//! Env:
//! - `AUTH_MODE`, `CLERK_ISSUER`, `CLERK_AUTHORIZED_PARTIES`, `APP_ENV`: see
//!   `infra_auth::from_env`.
//! - `DYNAMODB_TABLE` / `DYNAMODB_ENDPOINT`: as in `workspace` (neither:
//!   in-memory, refused when `APP_ENV=prod`).
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for `entitlements.changed`; unset:
//!   in-memory bus.
//! - `WORKSPACE_API_URL`: base URL of the `workspace` API (default
//!   `http://localhost:8082`).
//! - Secret `internal_api_token` (env `INTERNAL_API_TOKEN`, or SSM
//!   `<SSM_PREFIX>/internal_api_token`): enables the internal read; unset
//!   disables it.
//! - `CORS_ALLOWED_ORIGINS`: comma separated app origins
//!   and admin portal origins (default `http://localhost:3000,http://localhost:5173`).

use std::sync::Arc;

use infra_auth::SharedVerifier;
use infra_clock::{SharedClock, SystemClock};
use infra_db::Db;
use infra_event_bus::{EventBus, MemoryBus};

pub struct Config {
    pub db: Db,
    pub verifier: SharedVerifier,
    pub bus: Arc<dyn EventBus>,
    pub clock: SharedClock,
    pub workspace_api_url: String,
    pub internal_token: Option<String>,
    pub cors_origins: Vec<String>,
}

fn prod() -> bool {
    matches!(
        std::env::var("APP_ENV").as_deref(),
        Ok("prod" | "production")
    )
}

impl Config {
    pub async fn from_env() -> Result<Self, String> {
        let verifier = infra_auth::from_env()?;
        let table = std::env::var("DYNAMODB_TABLE").unwrap_or_else(|_| "waba-watchdog".to_owned());
        let db = if let Ok(endpoint) = std::env::var("DYNAMODB_ENDPOINT") {
            infra_db::dynamodb::local(&endpoint, &table)
                .await
                .map_err(|e| format!("DynamoDB Local: {e}"))?
        } else if std::env::var_os("DYNAMODB_TABLE").is_some() {
            infra_db::dynamodb::from_env(table).await
        } else {
            if prod() {
                return Err("DYNAMODB_TABLE is required when APP_ENV=prod".to_owned());
            }
            tracing::warn!("no DYNAMODB_TABLE / DYNAMODB_ENDPOINT: using in-memory store");
            Db::memory()
        };
        let bus: Arc<dyn EventBus> = match std::env::var("EVENT_BUS_TOPIC_ARN") {
            Ok(topic_arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(topic_arn).await),
            Err(_) => Arc::new(MemoryBus::new()),
        };
        let secrets = infra_secrets::from_env().await;
        let internal_token = match secrets.get(infra_secrets::names::INTERNAL_API_TOKEN).await {
            Ok(t) => Some(t),
            Err(infra_secrets::Error::NotFound(_)) => {
                tracing::warn!("no internal_api_token: internal read disabled");
                None
            }
            Err(e) => return Err(e.to_string()),
        };
        let workspace_api_url = std::env::var("WORKSPACE_API_URL")
            .unwrap_or_else(|_| "http://localhost:8082".to_owned());
        let cors_origins = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:3000,http://localhost:5173".to_owned())
            .split(',')
            .map(|o| o.trim().trim_end_matches('/').to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        Ok(Config {
            db,
            verifier,
            bus,
            clock: Arc::new(SystemClock),
            workspace_api_url,
            internal_token,
            cors_origins,
        })
    }
}
