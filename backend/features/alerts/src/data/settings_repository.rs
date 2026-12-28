//! Repository impls of the product settings (ticket 40): Alert Threshold
//! values (admin defaults, Workspace overrides) and the versions of the
//! operator Playbook texts. Operator changes are audited in the same
//! transaction (`infra-audit`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_db::{Db, Query, Transaction};
use serde_json::{Value, json};

use crate::data::datasources::db_datasource::{
    AlertThresholdDefaultRow, AlertThresholdOverrideRow, GLOBAL, PlaybookVersionRow,
};
use crate::data::repository_impl::storage;
use crate::domain::entities::playbook::PlaybookVariant;
use crate::domain::entities::playbook_content::{Operator, PlaybookVersion, customized_locales};
use crate::domain::repositories::{
    AdminThresholdChange, PlaybookRepository, StoreError, StoredThreshold, ThresholdRepository,
};

/// Audit actions.
pub const THRESHOLD_SET: &str = "alerts.threshold.set";
pub const THRESHOLD_CLEARED: &str = "alerts.threshold.cleared";
pub const PLAYBOOK_SAVED: &str = "alerts.playbook.saved";

/// Most rows read per partition (registry entries, history page).
const MAX_ROWS: usize = 200;

fn actor(o: &Operator) -> Actor {
    Actor::new(&o.id, &o.email)
}

#[derive(Clone)]
pub struct DbThresholds {
    db: Db,
    audit: AuditLog,
}

impl DbThresholds {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }
}

#[async_trait]
impl ThresholdRepository for DbThresholds {
    async fn admin_defaults(&self) -> Result<Vec<StoredThreshold>, StoreError> {
        let page = self
            .db
            .table::<AlertThresholdDefaultRow>()
            .query(Query::partition(GLOBAL).limit(MAX_ROWS))
            .await
            .map_err(storage)?;
        Ok(page
            .items
            .into_iter()
            .map(|r| StoredThreshold {
                key: r.key,
                value: r.value,
                updated_at: r.updated_at,
                updated_by: r.updated_by,
                reason: r.reason,
            })
            .collect())
    }

    async fn workspace_overrides(&self, ws: &str) -> Result<Vec<StoredThreshold>, StoreError> {
        let page = self
            .db
            .table::<AlertThresholdOverrideRow>()
            .query(Query::partition(ws).limit(MAX_ROWS))
            .await
            .map_err(storage)?;
        Ok(page
            .items
            .into_iter()
            .map(|r| StoredThreshold {
                key: r.key,
                value: r.value,
                updated_at: r.updated_at,
                updated_by: r.updated_by,
                reason: None,
            })
            .collect())
    }

    async fn set_admin_default(&self, c: &AdminThresholdChange) -> Result<(), StoreError> {
        let to_json = |v: &Option<_>| v.as_ref().map_or(Value::Null, |v| json!(v));
        let after = c.after.as_ref().map(|a| a.value.clone());
        let (tx, action) = match &c.after {
            Some(a) => (
                Transaction::new().put(&AlertThresholdDefaultRow {
                    scope: GLOBAL.to_owned(),
                    key: a.key.clone(),
                    value: a.value.clone(),
                    updated_at: a.updated_at,
                    updated_by: a.updated_by.clone(),
                    reason: a.reason.clone(),
                }),
                THRESHOLD_SET,
            ),
            None => (
                Transaction::new()
                    .delete::<AlertThresholdDefaultRow>(&AlertThresholdDefaultRow::key_of(&c.key)),
                THRESHOLD_CLEARED,
            ),
        };
        let entry = AuditEntry::new(
            c.at,
            actor(&c.operator),
            action,
            &format!("threshold.{}", c.key),
        )
        .change(to_json(&c.before), to_json(&after))
        .reason(c.reason.clone());
        self.db
            .transact(self.audit.stage(tx, &entry))
            .await
            .map_err(storage)
    }

    async fn set_workspace_override(
        &self,
        ws: &str,
        key: &str,
        value: Option<&StoredThreshold>,
    ) -> Result<(), StoreError> {
        let table = self.db.table::<AlertThresholdOverrideRow>();
        match value {
            Some(v) => table
                .put(&AlertThresholdOverrideRow {
                    workspace_id: ws.to_owned(),
                    key: key.to_owned(),
                    value: v.value.clone(),
                    updated_at: v.updated_at,
                    updated_by: v.updated_by.clone(),
                })
                .await
                .map(|_| ())
                .map_err(storage),
            None => table
                .delete(&AlertThresholdOverrideRow::key_of(ws, key))
                .await
                .map_err(storage),
        }
    }
}

/// Playbook versions. Saved versions never change, so this instance
/// keeps the ones it read (Alerts list and deliveries read the same few).
#[derive(Clone)]
pub struct DbPlaybooks {
    db: Db,
    audit: AuditLog,
    cache: Arc<Mutex<HashMap<(String, u32), PlaybookVersion>>>,
}

impl DbPlaybooks {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
            cache: Arc::default(),
        }
    }
}

/// Audit value of a version. The texts go in `after` only (the previous
/// texts are in the previous version row), so the entry stays well under
/// the item size limit.
fn summary(v: Option<&PlaybookVersion>, with_content: bool) -> Value {
    match v {
        None => Value::Null,
        Some(v) if with_content => json!({
            "version": v.version,
            "customized_locales": customized_locales(&v.content),
            "content": v.content,
        }),
        Some(v) => json!({
            "version": v.version,
            "customized_locales": customized_locales(&v.content),
        }),
    }
}

#[async_trait]
impl PlaybookRepository for DbPlaybooks {
    async fn current(
        &self,
        variant: PlaybookVariant,
    ) -> Result<Option<PlaybookVersion>, StoreError> {
        Ok(self.history(variant, 1).await?.into_iter().next())
    }

    async fn version(
        &self,
        variant: PlaybookVariant,
        version: u32,
    ) -> Result<Option<PlaybookVersion>, StoreError> {
        let key = (variant.key().to_owned(), version);
        if let Some(v) = self.cache.lock().expect("cache").get(&key) {
            return Ok(Some(v.clone()));
        }
        let row = self
            .db
            .table::<PlaybookVersionRow>()
            .get(&PlaybookVersionRow::key_of(variant.key(), version))
            .await
            .map_err(storage)?;
        if let Some(r) = &row {
            self.cache
                .lock()
                .expect("cache")
                .insert(key, r.version.clone());
        }
        Ok(row.map(|r| r.version))
    }

    async fn history(
        &self,
        variant: PlaybookVariant,
        limit: usize,
    ) -> Result<Vec<PlaybookVersion>, StoreError> {
        let page = self
            .db
            .table::<PlaybookVersionRow>()
            .query(
                Query::partition(variant.key())
                    .reverse()
                    .limit(limit.clamp(1, MAX_ROWS)),
            )
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().map(|r| r.version).collect())
    }

    async fn save(
        &self,
        previous: Option<&PlaybookVersion>,
        next: &PlaybookVersion,
    ) -> Result<(), StoreError> {
        // The version number is the lock: a concurrent save of the same
        // number fails `put_if_absent`.
        let tx = Transaction::new().put_if_absent(&PlaybookVersionRow::new(next));
        let entry = AuditEntry::new(
            next.at,
            actor(&next.by),
            PLAYBOOK_SAVED,
            &format!("playbook.{}", next.variant),
        )
        .change(summary(previous, false), summary(Some(next), true))
        .reason(next.reason.clone());
        self.db
            .transact(self.audit.stage(tx, &entry))
            .await
            .map_err(storage)
    }
}
