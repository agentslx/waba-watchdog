//! Runtime config, read from env in `main.rs`. Tests build it directly
//! (`Db::memory()`, `FakeTokenVerifier`).
//!
//! Env:
//! - `AUTH_MODE` (`clerk` default | `dev`), `CLERK_ISSUER`,
//!   `CLERK_AUTHORIZED_PARTIES`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_TABLE`: physical table (AWS). `DYNAMODB_ENDPOINT`: DynamoDB
//!   Local (creates the table). Neither set: in-memory store (data is lost
//!   on restart; local dev only, refused when `APP_ENV=prod`).
//! - `CORS_ALLOWED_ORIGINS`: comma separated app origins
//!   (default `http://localhost:3000`).

use infra_auth::SharedVerifier;
use infra_db::Db;

pub struct Config {
    pub db: Db,
    pub verifier: SharedVerifier,
    pub cors_origins: Vec<String>,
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
            .unwrap_or_else(|_| "http://localhost:3000".to_owned())
            .split(',')
            .map(|o| o.trim().trim_end_matches('/').to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        Ok(Config {
            db,
            verifier,
            cors_origins,
        })
    }
}
