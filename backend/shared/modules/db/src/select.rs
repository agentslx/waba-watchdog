//! Which store a Lambda uses, chosen from env. One place for every feature's
//! composition root (`Infra::from_config`).
//!
//! - `DYNAMODB_ENDPOINT` set: DynamoDB Local at that URL (creates the table;
//!   `make db`). Table `DYNAMODB_TABLE`, default [`DEFAULT_TABLE`].
//! - else `DYNAMODB_TABLE` set: that physical table in AWS (Pulumi).
//! - neither: in-memory store (lost on restart; local dev only, refused with
//!   `APP_ENV=prod` and on Lambda, see `infra_env::deployed`).
//!
//! Empty values count as unset.

use crate::{Db, Error};

/// Table name when only `DYNAMODB_ENDPOINT` is set (DynamoDB Local).
pub const DEFAULT_TABLE: &str = "saas-template";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbConfig {
    /// In-process store (default locally).
    Memory,
    /// DynamoDB Local (`DYNAMODB_ENDPOINT`).
    DynamoDbLocal { endpoint: String, table: String },
    /// The real single table (`DYNAMODB_TABLE`, AWS).
    DynamoDb { table: String },
}

impl DbConfig {
    /// Reads the process env.
    pub fn from_env() -> Result<Self, String> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// Same rules over any variable source (tests).
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name: &str| var(name).filter(|v| !v.trim().is_empty());
        Ok(match (var("DYNAMODB_ENDPOINT"), var("DYNAMODB_TABLE")) {
            (Some(endpoint), table) => DbConfig::DynamoDbLocal {
                endpoint,
                table: table.unwrap_or_else(|| DEFAULT_TABLE.to_owned()),
            },
            (None, Some(table)) => DbConfig::DynamoDb { table },
            (None, None) => {
                if infra_env::deployed_in(var) {
                    return Err(
                        "DYNAMODB_TABLE is required with APP_ENV=prod and on Lambda".to_owned()
                    );
                }
                DbConfig::Memory
            }
        })
    }

    pub fn is_memory(&self) -> bool {
        matches!(self, DbConfig::Memory)
    }

    /// Opens the store (AWS config from env for `DynamoDb`).
    pub async fn connect(&self) -> Result<Db, Error> {
        match self {
            DbConfig::Memory => {
                tracing::warn!("no DYNAMODB_TABLE / DYNAMODB_ENDPOINT: using in-memory store");
                Ok(Db::memory())
            }
            DbConfig::DynamoDbLocal { endpoint, table } => {
                crate::dynamodb::local(endpoint, table).await
            }
            DbConfig::DynamoDb { table } => Ok(crate::dynamodb::from_env(table.clone()).await),
        }
    }
}
