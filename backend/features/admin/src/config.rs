//! Runtime config, read from env in `main.rs`. Tests build it directly
//! (`Db::memory()`, `FakeTokenVerifier`).
//!
//! Env (same names as `workspace`; it reads the same table):
//! - `AUTH_MODE` (`clerk` default | `dev`), `CLERK_ISSUER`,
//!   `CLERK_AUTHORIZED_PARTIES` (must include the admin portal origin),
//!   `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_TABLE`: physical table (AWS). `DYNAMODB_ENDPOINT`: DynamoDB
//!   Local. Neither set: in-memory store (empty; local dev only, refused
//!   when `APP_ENV=prod`).
//! - `CORS_ALLOWED_ORIGINS`: comma separated admin portal origins
//!   (default `http://localhost:5173`).

use std::sync::Arc;

use infra_auth::SharedVerifier;
use infra_clock::{SharedClock, SystemClock};
use infra_db::Db;

pub struct Config {
    pub db: Db,
    pub verifier: SharedVerifier,
    pub cors_origins: Vec<String>,
    /// Flag/audit times and health days (tests: `FakeClock`).
    pub clock: SharedClock,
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
            if matches!(
                std::env::var("APP_ENV").as_deref(),
                Ok("prod" | "production")
            ) {
                return Err("DYNAMODB_TABLE is required when APP_ENV=prod".to_owned());
            }
            tracing::warn!("no DYNAMODB_TABLE / DYNAMODB_ENDPOINT: using in-memory store");
            Db::memory()
        };
        let cors_origins = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:5173".to_owned())
            .split(',')
            .map(|o| o.trim().trim_end_matches('/').to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        Ok(Config {
            db,
            verifier,
            cors_origins,
            clock: Arc::new(SystemClock),
        })
    }
}
