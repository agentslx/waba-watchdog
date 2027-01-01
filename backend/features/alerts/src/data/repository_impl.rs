//! Repository impls over the tables API (`datasources::db_datasource`) and
//! the `workspace` read model.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Cursor, Db, Error, Query, Range, Transaction, Version};
use workspace::directory::{Directory, DirectoryError};

use crate::data::datasources::db_datasource::{
    ALERTS_BY_KIND, ALERTS_BY_STATE, AlertActiveRow, AlertFrequencyCapCooldownRow, AlertRow,
    AlertSignalRow, DUE, DUE_DELIVERIES, DeliveryRow, kind_partition, state_partition,
};
use crate::domain::entities::alert::Alert;
use crate::domain::entities::delivery::Delivery;
use crate::domain::repositories::{
    AlertFilter, AlertRepository, JoinAlert, OpenAlert, OutboxRepository, Rev, StoreError, Stored,
    WorkspaceDirectory,
};

pub(crate) fn storage(e: Error) -> StoreError {
    match e {
        Error::ConditionFailed => StoreError::Conflict,
        e => StoreError::Storage(e.to_string()),
    }
}

pub(crate) fn rev(v: Version) -> Rev {
    Rev(Arc::new(v))
}

pub(crate) fn version(r: &Rev) -> Result<&Version, StoreError> {
    r.0.downcast_ref::<Version>()
        .ok_or_else(|| StoreError::Storage("foreign revision".into()))
}

fn encode(c: Cursor) -> String {
    hex::encode(c.as_str())
}

fn decode(c: &str) -> Result<Cursor, StoreError> {
    let bytes = hex::decode(c).map_err(|_| StoreError::Storage("invalid cursor".into()))?;
    String::from_utf8(bytes)
        .map(Cursor::from_string)
        .map_err(|_| StoreError::Storage("invalid cursor".into()))
}

#[derive(Clone)]
pub struct DbAlerts {
    db: Db,
}

impl DbAlerts {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

/// Error for a cursor the client sent that does not decode.
pub fn is_invalid_cursor(e: &StoreError) -> bool {
    matches!(e, StoreError::Storage(m) if m == "invalid cursor")
}

#[async_trait]
impl AlertRepository for DbAlerts {
    async fn signal_seen(&self, ws: &str, signal_id: &str) -> Result<bool, StoreError> {
        let row = self
            .db
            .table::<AlertSignalRow>()
            .get(&AlertSignalRow::key_of(ws, signal_id))
            .await
            .map_err(storage)?;
        Ok(row.is_some())
    }

    async fn active(&self, ws: &str, key: &str) -> Result<Option<Stored<Alert>>, StoreError> {
        let Some(active) = self
            .db
            .table::<AlertActiveRow>()
            .get(&AlertActiveRow::key_of(ws, key))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        let alert = self.get(ws, &active.alert_id).await?;
        Ok(alert.filter(|a| a.item.state.is_active()))
    }

    async fn open(&self, c: &OpenAlert) -> Result<(), StoreError> {
        let a = &c.alert;
        let key = a.dedupe_key();
        let mut tx = Transaction::new()
            .put_if_absent(&AlertRow::new(a))
            .put_if_absent(&AlertSignalRow {
                workspace_id: a.workspace_id.clone(),
                signal_id: a.signal_id.clone(),
                alert_id: a.id.clone(),
                at: a.created_at,
            });
        let active = AlertActiveRow {
            workspace_id: a.workspace_id.clone(),
            dedupe_key: key.clone(),
            alert_id: a.id.clone(),
        };
        // Overwrite: the key may still point at a superseded or resolved
        // Alert (the superseded Alert's version check guards that race).
        tx = tx.put(&active);
        for s in &c.superseded {
            tx = tx.put_if_version(&AlertRow::new(&s.item), version(&s.rev)?);
            let old_key = s.item.dedupe_key();
            if old_key != key {
                tx =
                    tx.delete::<AlertActiveRow>(&AlertActiveRow::key_of(&a.workspace_id, &old_key));
            }
        }
        for d in &c.deliveries {
            tx = tx.put_if_absent(&DeliveryRow::new(d));
        }
        self.db.transact(tx).await.map_err(storage)
    }

    async fn join(&self, c: &JoinAlert) -> Result<(), StoreError> {
        let a = &c.alert.item;
        let tx = Transaction::new()
            .put_if_absent(&AlertSignalRow {
                workspace_id: a.workspace_id.clone(),
                signal_id: c.signal_id.clone(),
                alert_id: a.id.clone(),
                at: a.updated_at,
            })
            .put_if_version(&AlertRow::new(a), version(&c.alert.rev)?);
        self.db.transact(tx).await.map_err(storage)
    }

    async fn get(&self, ws: &str, id: &str) -> Result<Option<Stored<Alert>>, StoreError> {
        let row = self
            .db
            .table::<AlertRow>()
            .get_versioned(&AlertRow::key_of(ws, id))
            .await
            .map_err(storage)?;
        Ok(row.map(|v| Stored {
            item: v.item.alert,
            rev: rev(v.version),
        }))
    }

    async fn update(&self, alert: &Alert, r: &Rev) -> Result<(), StoreError> {
        let mut tx = Transaction::new().put_if_version(&AlertRow::new(alert), version(r)?);
        if !alert.state.is_active() {
            // Release the key only if it still points at this Alert.
            let key = AlertActiveRow::key_of(&alert.workspace_id, &alert.dedupe_key());
            let current = self
                .db
                .table::<AlertActiveRow>()
                .get(&key)
                .await
                .map_err(storage)?;
            if current.is_some_and(|c| c.alert_id == alert.id) {
                tx = tx.delete::<AlertActiveRow>(&key);
            }
        }
        self.db.transact(tx).await.map_err(storage)
    }

    async fn list(
        &self,
        ws: &str,
        filter: &AlertFilter,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<Alert>, Option<String>), StoreError> {
        let base = match (filter.state, filter.kind) {
            (Some(state), _) => Query::index(ALERTS_BY_STATE, state_partition(ws, state.as_str())),
            (None, Some(kind)) => Query::index(ALERTS_BY_KIND, kind_partition(ws, kind.as_str())),
            (None, None) => Query::partition(ws),
        };
        let table = self.db.table::<AlertRow>();
        // State + type: the state index, type checked per item; pages are
        // read until `limit` matches or the end.
        let post_filter = filter.state.is_some() && filter.kind.is_some();
        let mut after = cursor.map(decode).transpose()?;
        let mut out = Vec::new();
        loop {
            let mut q = base.clone().reverse().limit(limit);
            if let Some(c) = after.take() {
                q = q.after(c);
            }
            let page = table.query(q).await.map_err(storage)?;
            for row in page.items {
                if !post_filter || Some(row.alert.kind) == filter.kind {
                    out.push(row.alert);
                }
            }
            match page.next {
                Some(next) if post_filter && out.len() < limit => after = Some(next),
                next => return Ok((out, next.map(encode))),
            }
        }
    }
    async fn claim_frequency_cap_cooldown(
        &self,
        ws: &str,
        waba_id: &str,
        now: i64,
        secs: i64,
    ) -> Result<bool, StoreError> {
        let row = AlertFrequencyCapCooldownRow {
            workspace_id: ws.to_owned(),
            waba_id: waba_id.to_owned(),
            until: now + secs,
        };
        let table = self.db.table::<AlertFrequencyCapCooldownRow>();
        match table.put_if_absent(&row).await {
            Ok(_) => return Ok(true),
            Err(Error::ConditionFailed) => {}
            Err(e) => return Err(storage(e)),
        }
        // TTL deletion is lazy in DynamoDB: an ended cooldown may still be
        // there.
        let key = AlertFrequencyCapCooldownRow::key_of(ws, waba_id);
        match table.get_versioned(&key).await.map_err(storage)? {
            Some(v) if v.item.until <= now => match table.put_if_version(&row, &v.version).await {
                Ok(_) => Ok(true),
                Err(Error::ConditionFailed) => Ok(false),
                Err(e) => Err(storage(e)),
            },
            Some(_) => Ok(false),
            None => Ok(table.put_if_absent(&row).await.is_ok()),
        }
    }

    async fn release_frequency_cap_cooldown(
        &self,
        ws: &str,
        waba_id: &str,
    ) -> Result<(), StoreError> {
        self.db
            .table::<AlertFrequencyCapCooldownRow>()
            .delete(&AlertFrequencyCapCooldownRow::key_of(ws, waba_id))
            .await
            .map_err(storage)
    }
}

#[derive(Clone)]
pub struct DbOutbox {
    db: Db,
}

impl DbOutbox {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl OutboxRepository for DbOutbox {
    async fn due(&self, now: i64, limit: usize) -> Result<Vec<Delivery>, StoreError> {
        // `~` sorts after `#`: every row due at or before `now`.
        let q = Query::index(DUE_DELIVERIES, DUE)
            .range(Range::AtMost(format!("{:010}~", now.max(0))))
            .limit(limit);
        let page = self
            .db
            .table::<DeliveryRow>()
            .query(q)
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().map(|r| r.delivery).collect())
    }

    async fn of_alert(&self, ws: &str, alert_id: &str) -> Result<Vec<Delivery>, StoreError> {
        let q = Query::partition(ws).prefix(format!("{alert_id}#"));
        let page = self
            .db
            .table::<DeliveryRow>()
            .query(q)
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().map(|r| r.delivery).collect())
    }

    async fn get(
        &self,
        ws: &str,
        alert_id: &str,
        channel_id: &str,
    ) -> Result<Option<Stored<Delivery>>, StoreError> {
        let row = self
            .db
            .table::<DeliveryRow>()
            .get_versioned(&DeliveryRow::key_of(ws, alert_id, channel_id))
            .await
            .map_err(storage)?;
        Ok(row.map(|v| Stored {
            item: v.item.delivery,
            rev: rev(v.version),
        }))
    }

    async fn save(&self, d: &Delivery, r: &Rev) -> Result<Rev, StoreError> {
        self.db
            .table::<DeliveryRow>()
            .put_if_version(&DeliveryRow::new(d), version(r)?)
            .await
            .map(rev)
            .map_err(storage)
    }
}

pub(crate) fn directory_error(e: DirectoryError) -> StoreError {
    StoreError::Storage(e.to_string())
}

/// Workspace facts from the `workspace` read model.
#[derive(Clone)]
pub struct DirectoryWorkspaces {
    directory: Directory,
}

impl DirectoryWorkspaces {
    pub fn new(db: Db) -> Self {
        Self {
            directory: Directory::new(db),
        }
    }
}

#[async_trait]
impl WorkspaceDirectory for DirectoryWorkspaces {
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError> {
        let members = self
            .directory
            .memberships(user_id)
            .await
            .map_err(directory_error)?;
        Ok(members.into_iter().next().map(|m| m.workspace_id))
    }

    async fn timezone(&self, ws: &str) -> Result<String, StoreError> {
        let w = self
            .directory
            .workspace(ws)
            .await
            .map_err(directory_error)?;
        Ok(w.map_or_else(|| "UTC".to_owned(), |w| w.timezone))
    }

    async fn membership(&self, user_id: &str) -> Result<Option<(String, bool)>, StoreError> {
        let members = self
            .directory
            .memberships(user_id)
            .await
            .map_err(directory_error)?;
        Ok(members
            .into_iter()
            .next()
            .map(|m| (m.workspace_id, m.role == "owner")))
    }
}
