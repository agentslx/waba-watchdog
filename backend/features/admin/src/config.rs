//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles). Tests build `Infra` directly
//! (`Db::memory()`, `FakeTokenVerifier`, `FakeClock`).
//!
//! Env (same names as `workspace`; it reads the same table):
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig` (point
//!   it at the same table as `workspace` to see signed-up users).

use std::sync::Arc;

use infra_db::DbConfig;

use crate::Infra;

pub struct Config {
    pub db: DbConfig,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Config {
            db: DbConfig::from_env()?,
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        Ok(Infra {
            db: config.db.connect().await?,
            verifier: infra_auth::from_env().await?,
            clock: Arc::new(infra_clock::SystemClock),
            flag_catalog: shared_entities::flag_catalog::CATALOG,
        })
    }
}
