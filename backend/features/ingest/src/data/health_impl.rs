//! `HealthRecorder` over the tables API (`connection_health`), plus the
//! read side used by the connection views.
//!
//! Webhooks are the hot path: an event or the same issue for one scope is
//! written at most once per [`WRITE_INTERVAL_SECS`] per Lambda instance
//! (in-memory memo, no read before write), so a busy WABA or a flood of
//! badly signed POSTs costs a bounded number of writes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use infra_db::{Db, Page, Query};

use crate::data::datasources::db_datasource::{ConnectionHealthRow, HEALTH_SCOPE_CONNECTION};
use crate::data::repository_impl::repo_err;
use crate::domain::entities::connection_health::{
    HealthIssue, HealthScope, IssueCode, Signal, SubscriptionStatus, WabaHealth,
};
use crate::domain::repositories::{HealthReader, HealthRecorder, RepositoryError};

pub const WRITE_INTERVAL_SECS: i64 = 60;
/// Memo entries before the memo is cleared (bounds memory).
const MEMO_MAX: usize = 10_000;

const EVENT: &str = "event";
const POLL: &str = "poll";
const ISSUE: &str = "issue";
const SUBSCRIPTION: &str = "subscription";

#[derive(Clone)]
pub struct DbHealthStore {
    db: Db,
    memo: Arc<Mutex<HashMap<String, i64>>>,
}

impl DbHealthStore {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            memo: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// False when the same signal was written recently by this instance.
    fn due(&self, memo_key: String, at: i64) -> bool {
        let mut memo = self.memo.lock().unwrap_or_else(|e| e.into_inner());
        if memo
            .get(&memo_key)
            .is_some_and(|last| at - last < WRITE_INTERVAL_SECS)
        {
            return false;
        }
        if memo.len() >= MEMO_MAX {
            memo.clear();
        }
        memo.insert(memo_key, at);
        true
    }

    fn forget(&self, memo_key: &str) {
        self.memo
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(memo_key);
    }

    /// Every health row of the connection.
    pub async fn rows(
        &self,
        connection_id: &str,
    ) -> Result<Vec<ConnectionHealthRow>, RepositoryError> {
        let table = self.db.table::<ConnectionHealthRow>();
        let query = Query::partition(connection_id);
        let mut rows = Vec::new();
        let mut page: Page<ConnectionHealthRow> =
            table.query(query.clone()).await.map_err(repo_err)?;
        loop {
            rows.append(&mut page.items);
            match page.next.take() {
                Some(cursor) => {
                    page = table
                        .query(query.clone().after(cursor))
                        .await
                        .map_err(repo_err)?;
                }
                None => return Ok(rows),
            }
        }
    }
}

/// Health of `waba_id` from the connection's rows (connection-wide issue
/// merged in; unknown codes are ignored).
pub fn waba_health(rows: &[ConnectionHealthRow], waba_id: &str) -> WabaHealth {
    let mut health = WabaHealth::default();
    let issue_of = |row: &ConnectionHealthRow| {
        row.code
            .as_deref()
            .and_then(IssueCode::parse)
            .map(|code| HealthIssue { code, at: row.at })
    };
    for row in rows.iter().filter(|r| r.scope == waba_id) {
        match row.kind.as_str() {
            EVENT => health.last_event_at = Some(row.at),
            POLL => health.last_poll_at = Some(row.at),
            ISSUE => health.merge_issue(issue_of(row)),
            SUBSCRIPTION => {
                health.subscription = row
                    .code
                    .as_deref()
                    .and_then(SubscriptionStatus::parse)
                    .map(|s| (s, row.at));
            }
            _ => {}
        }
    }
    for row in rows
        .iter()
        .filter(|r| r.scope == HEALTH_SCOPE_CONNECTION && r.kind == ISSUE)
    {
        health.merge_issue(issue_of(row));
    }
    health
}

#[async_trait]
impl HealthReader for DbHealthStore {
    async fn waba_health(
        &self,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<WabaHealth, RepositoryError> {
        Ok(waba_health(&self.rows(connection_id).await?, waba_id))
    }
}

#[async_trait]
impl HealthRecorder for DbHealthStore {
    async fn record(
        &self,
        connection_id: &str,
        scope: &HealthScope,
        signal: Signal,
    ) -> Result<(), RepositoryError> {
        let scope = match scope {
            HealthScope::Connection => HEALTH_SCOPE_CONNECTION.to_owned(),
            HealthScope::Waba(id) => id.clone(),
        };
        let (kind, at, code, throttled) = match signal {
            Signal::Event { at } => (EVENT, at, None, true),
            Signal::Poll { at } => (POLL, at, None, false),
            Signal::Issue(HealthIssue { code, at }) => (ISSUE, at, Some(code.as_str()), true),
            Signal::Subscription { status, at } => (SUBSCRIPTION, at, Some(status.as_str()), false),
        };
        let memo_key = format!("{connection_id}|{scope}|{kind}|{}", code.unwrap_or(""));
        if throttled && !self.due(memo_key.clone(), at) {
            return Ok(());
        }
        let row = ConnectionHealthRow {
            connection_id: connection_id.to_owned(),
            scope,
            kind: kind.to_owned(),
            at,
            code: code.map(str::to_owned),
        };
        let result = self.db.table::<ConnectionHealthRow>().put(&row).await;
        if result.is_err() && throttled {
            self.forget(&memo_key);
        }
        result.map(|_| ()).map_err(repo_err)
    }
}
