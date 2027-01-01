//! Global daily FX rates storage (`fx_rate`, ticket 30): one row per date
//! under one global partition, the same pattern as `rate_card_version`.
//! Rows are never overwritten.

use std::collections::BTreeMap;

use async_trait::async_trait;
use infra_db::{Db, Entity, Error as DbError, Key, Query, Range};
use serde::{Deserialize, Serialize};

use crate::domain::entities::fx::FxRate;
use crate::domain::repositories::{FxRateRepository, RepoError};

/// Every FX row lives under this parent; the sort key is the date.
const ALL: &str = "fx_rate";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRateRow {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// ISO 4217 code -> units per 1 EUR (decimal strings).
    pub rates: BTreeMap<String, String>,
}

impl FxRateRow {
    pub fn key_of(date: &str) -> Key {
        Key::new(ALL, date)
    }
}

impl Entity for FxRateRow {
    const TABLE: &'static str = "fx_rate";

    fn key(&self) -> Key {
        Self::key_of(&self.date)
    }
}

fn to_domain(row: FxRateRow) -> FxRate {
    FxRate {
        date: row.date,
        rates: row.rates,
    }
}

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

#[derive(Clone)]
pub struct DbFxRates {
    db: Db,
}

impl DbFxRates {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl FxRateRepository for DbFxRates {
    async fn rate_on(&self, date: &str) -> Result<Option<FxRate>, RepoError> {
        let row = self
            .db
            .table::<FxRateRow>()
            .get(&FxRateRow::key_of(date))
            .await
            .map_err(storage)?;
        Ok(row.map(to_domain))
    }

    async fn latest_at_or_before(&self, date: &str) -> Result<Option<FxRate>, RepoError> {
        let page = self
            .db
            .table::<FxRateRow>()
            .query(
                Query::partition(ALL)
                    .range(Range::AtMost(date.to_owned()))
                    .reverse()
                    .limit(1),
            )
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().next().map(to_domain))
    }

    async fn add(&self, rate: &FxRate) -> Result<bool, RepoError> {
        let row = FxRateRow {
            date: rate.date.clone(),
            rates: rate.rates.clone(),
        };
        match self.db.table::<FxRateRow>().put_if_absent(&row).await {
            Ok(_) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }
}
