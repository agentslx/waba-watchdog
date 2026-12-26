//! `make seed`: create a Meta App Connection in a persistent db (DynamoDB
//! Local via `DYNAMODB_ENDPOINT`, or AWS via `DYNAMODB_TABLE`) and print its
//! webhook URL + verify token. Env: see `ingest::dev_seed::SeedOptions`.
//!
//! Without Docker, run `make dev` with `META_APP_SECRET` set instead: the
//! in-memory server seeds itself at startup.

use ingest::Infra;
use ingest::config::{Config, DbConfig};
use ingest::dev_seed::{SeedOptions, seed};

#[tokio::main]
async fn main() -> Result<(), infra_runtime::Error> {
    let config = Config::from_env()?;
    if matches!(config.db, DbConfig::Memory) {
        return Err(
            "set DYNAMODB_ENDPOINT (make db) or DYNAMODB_TABLE: an in-memory seed \
                    would be lost; or run `make dev` with META_APP_SECRET set"
                .into(),
        );
    }
    let options = SeedOptions::from_env().ok_or("META_APP_SECRET is not set")?;
    let infra = Infra::from_config(&config).await?;
    seed(&infra, options).await
}
