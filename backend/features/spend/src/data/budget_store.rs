//! Daily Budgets (tables `budget`, `budget_fired`), the read of the Alert
//! Threshold values that set the Budget percentages, and the signal
//! publisher over the event bus (ticket 32).

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Entity, Error as DbError, Key, Query};
use infra_event_bus::{Envelope, EventBus};
use serde::{Deserialize, Serialize};
use shared_entities::budget::{
    self, BudgetScope, BudgetThresholdLevel, BudgetThresholdReached, DEFAULT_EXCEEDED_PERCENT,
    DEFAULT_WARNING_PERCENT, EXCEEDED_PERCENT_KEY, MAX_PERCENT, MIN_PERCENT, WARNING_PERCENT_KEY,
};

use crate::domain::entities::budget::Budget;
use crate::domain::repositories::{
    BudgetRepository, BudgetSignalPublisher, BudgetThresholdPercentages, BudgetThresholds,
    RepoError,
};

const FIRED_TTL_SECS: i64 = 35 * 86_400;
const GLOBAL: &str = "global";
const MAX_THRESHOLD_ROWS: usize = 100;

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

/// One Budget of a Workspace (`workspace_id` / `workspace` or
/// `waba#<waba_id>`). Kept until the user clears it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetRow {
    pub workspace_id: String,
    pub sort: String,
    pub scope: String,
    pub waba_id: Option<String>,
    pub amount_micros: i64,
    pub updated_at: i64,
    pub updated_by: String,
}

impl BudgetRow {
    pub fn sort_key(scope: BudgetScope, waba_id: Option<&str>) -> String {
        match scope {
            BudgetScope::Workspace => "workspace".to_owned(),
            BudgetScope::Waba => format!("waba#{}", waba_id.unwrap_or_default()),
        }
    }

    pub fn key_of(workspace_id: &str, scope: BudgetScope, waba_id: Option<&str>) -> Key {
        Key::new(workspace_id, Self::sort_key(scope, waba_id))
    }
}

impl Entity for BudgetRow {
    const TABLE: &'static str = "budget";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.sort)
    }
}

/// Fired-marker of one Budget threshold for one local day and scope. Keeps
/// the 80%/100% Alerts to once per day each; expires after 35 days.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetFiredRow {
    pub workspace_id: String,
    pub fired_key: String,
    pub local_date: String,
    pub scope: String,
    pub waba_id: Option<String>,
    pub level: String,
    pub threshold_percent: i64,
    pub at: i64,
}

impl BudgetFiredRow {
    pub fn sort_key(
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
    ) -> String {
        format!(
            "{local_date}#{}#{}#{}",
            scope.as_str(),
            waba_id.unwrap_or("-"),
            level.as_str()
        )
    }

    pub fn key_of(
        workspace_id: &str,
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
    ) -> Key {
        Key::new(
            workspace_id,
            Self::sort_key(local_date, scope, waba_id, level),
        )
    }
}

impl Entity for BudgetFiredRow {
    const TABLE: &'static str = "budget_fired";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.fired_key)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.at + FIRED_TTL_SECS)
    }
}

fn row_to_budget(row: BudgetRow) -> Option<Budget> {
    let scope = BudgetScope::parse(&row.scope)?;
    Some(Budget {
        workspace_id: row.workspace_id,
        scope,
        waba_id: row.waba_id,
        amount_micros: row.amount_micros,
        updated_at: row.updated_at,
        updated_by: row.updated_by,
    })
}

#[derive(Clone)]
pub struct DbBudgets {
    db: Db,
}

impl DbBudgets {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl BudgetRepository for DbBudgets {
    async fn all(&self, workspace_id: &str) -> Result<Vec<Budget>, RepoError> {
        let page = self
            .db
            .table::<BudgetRow>()
            .query(Query::partition(workspace_id).limit(100))
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().filter_map(row_to_budget).collect())
    }

    async fn get(
        &self,
        workspace_id: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
    ) -> Result<Option<Budget>, RepoError> {
        let row = self
            .db
            .table::<BudgetRow>()
            .get(&BudgetRow::key_of(workspace_id, scope, waba_id))
            .await
            .map_err(storage)?;
        Ok(row.and_then(row_to_budget))
    }

    async fn put(&self, budget: &Budget) -> Result<(), RepoError> {
        let row = BudgetRow {
            workspace_id: budget.workspace_id.clone(),
            sort: BudgetRow::sort_key(budget.scope, budget.waba_id.as_deref()),
            scope: budget.scope.as_str().to_owned(),
            waba_id: budget.waba_id.clone(),
            amount_micros: budget.amount_micros,
            updated_at: budget.updated_at,
            updated_by: budget.updated_by.clone(),
        };
        self.db
            .table::<BudgetRow>()
            .put(&row)
            .await
            .map(|_| ())
            .map_err(storage)
    }

    async fn remove(
        &self,
        workspace_id: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
    ) -> Result<(), RepoError> {
        self.db
            .table::<BudgetRow>()
            .delete(&BudgetRow::key_of(workspace_id, scope, waba_id))
            .await
            .map_err(storage)
    }

    async fn fired(
        &self,
        workspace_id: &str,
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
    ) -> Result<bool, RepoError> {
        let row = self
            .db
            .table::<BudgetFiredRow>()
            .get(&BudgetFiredRow::key_of(
                workspace_id,
                local_date,
                scope,
                waba_id,
                level,
            ))
            .await
            .map_err(storage)?;
        Ok(row.is_some())
    }

    #[allow(clippy::too_many_arguments)] // mirrors the repository trait marker key
    async fn mark_fired(
        &self,
        workspace_id: &str,
        local_date: &str,
        scope: BudgetScope,
        waba_id: Option<&str>,
        level: BudgetThresholdLevel,
        threshold_percent: i64,
        at: i64,
    ) -> Result<bool, RepoError> {
        let row = BudgetFiredRow {
            workspace_id: workspace_id.to_owned(),
            fired_key: BudgetFiredRow::sort_key(local_date, scope, waba_id, level),
            local_date: local_date.to_owned(),
            scope: scope.as_str().to_owned(),
            waba_id: waba_id.map(str::to_owned),
            level: level.as_str().to_owned(),
            threshold_percent,
            at,
        };
        match self.db.table::<BudgetFiredRow>().put_if_absent(&row).await {
            Ok(_) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }
}

/// Read-only view of the Alert Threshold rows that set the Budget
/// percentages. Mirrors the `alerts` table shapes (`alert_threshold_default`
/// global partition and `alert_threshold_override` per Workspace).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThresholdDefaultRow {
    #[serde(default)]
    pub scope: String,
    pub key: String,
    pub value: serde_json::Value,
}

impl Entity for ThresholdDefaultRow {
    const TABLE: &'static str = "alert_threshold_default";
    fn key(&self) -> Key {
        Key::new(GLOBAL, &self.key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThresholdOverrideRow {
    pub workspace_id: String,
    pub key: String,
    pub value: serde_json::Value,
}

impl Entity for ThresholdOverrideRow {
    const TABLE: &'static str = "alert_threshold_override";
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.key)
    }
}

fn valid_percent(value: Option<&serde_json::Value>) -> Option<i64> {
    let value = value?.as_i64()?;
    (MIN_PERCENT..=MAX_PERCENT)
        .contains(&value)
        .then_some(value)
}

#[derive(Clone)]
pub struct DbBudgetThresholds {
    db: Db,
}

impl DbBudgetThresholds {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl BudgetThresholds for DbBudgetThresholds {
    async fn percentages(
        &self,
        workspace_id: &str,
    ) -> Result<BudgetThresholdPercentages, RepoError> {
        let defaults = self
            .db
            .table::<ThresholdDefaultRow>()
            .query(Query::partition(GLOBAL).limit(MAX_THRESHOLD_ROWS))
            .await
            .map_err(storage)?
            .items;
        let overrides = self
            .db
            .table::<ThresholdOverrideRow>()
            .query(Query::partition(workspace_id).limit(MAX_THRESHOLD_ROWS))
            .await
            .map_err(storage)?
            .items;
        let effective = |key: &str, fallback: i64| {
            let ws = overrides
                .iter()
                .find(|r| r.key == key)
                .and_then(|r| valid_percent(Some(&r.value)));
            let admin = defaults
                .iter()
                .find(|r| r.key == key)
                .and_then(|r| valid_percent(Some(&r.value)));
            ws.or(admin).unwrap_or(fallback)
        };
        Ok(BudgetThresholdPercentages {
            warning: effective(WARNING_PERCENT_KEY, DEFAULT_WARNING_PERCENT),
            exceeded: effective(EXCEEDED_PERCENT_KEY, DEFAULT_EXCEEDED_PERCENT),
        })
    }
}

/// Publishes `budget.threshold_reached` envelopes over the event bus.
pub struct BusBudgetSignals {
    bus: Arc<dyn EventBus>,
}

impl BusBudgetSignals {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl BudgetSignalPublisher for BusBudgetSignals {
    async fn publish(&self, signal: &BudgetThresholdReached) -> Result<(), RepoError> {
        let envelope = Envelope::new(
            budget::event_types::BUDGET_THRESHOLD_REACHED,
            budget::VERSION,
            signal.detected_at,
            signal,
        )
        .map_err(storage)?
        .with_id(signal.event_id())
        .workspace(&signal.workspace_id);
        self.bus.publish(&envelope).await.map_err(storage)
    }
}
