//! Audit log of operator actions (Plan/Entitlement overrides, feature flag
//! changes, ...): who, when, what, before/after, reason.
//!
//! Storage: table `audit_entry` over the tables API (ADR-0002). Key
//! `<workspace id | "global">` / `<at:012>#<id>`; index `audit_by_time`
//! (one partition `all`, same sort) lists everything newest first. No scans.
//! The module owns the table: writers and readers use only this API.
//!
//! ```ignore
//! let audit = AuditLog::new(db.clone());
//! audit.record(&entry).await?;                                   // alone
//! db.transact(audit.stage(Transaction::new().put_if_version(&row, &v), &entry)).await?; // with the change
//! let page = audit.list(&AuditQuery::workspace("ws_1", 25)).await?; // newest first, opaque `next`
//! ```

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use infra_db::{Cursor, Db, Entity, Index, Key, Query, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const AUDIT_BY_TIME: Index = Index::new("audit_by_time");
const ALL: &str = "all";
const GLOBAL: &str = "global";
/// Largest page.
pub const MAX_LIMIT: usize = 100;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The cursor is not one this log handed out.
    #[error("invalid cursor")]
    InvalidCursor,
    #[error("storage error: {0}")]
    Storage(#[from] infra_db::Error),
}

/// Who did it. `system` for automatic changes (e.g. an override expiring).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub id: String,
    pub email: String,
}

impl Actor {
    pub fn new(id: impl Into<String>, email: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            email: email.into(),
        }
    }

    /// The platform itself (scheduled jobs).
    pub fn system() -> Self {
        Self::new("system", "")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    /// Unix seconds.
    pub at: i64,
    pub actor: Actor,
    /// Dotted verb, e.g. `billing.override.set`, `flag.set`.
    pub action: String,
    /// What changed, e.g. `plan`, `limit.projects`, `flag.new_dashboard`.
    pub target: String,
    /// Workspace concerned; `None` for global changes.
    pub workspace_id: Option<String>,
    pub before: Value,
    pub after: Value,
    pub reason: Option<String>,
}

impl AuditEntry {
    /// New global entry with a fresh id, no change values and no reason. Add
    /// the rest by name: `.workspace(..)`, `.change(before, after)`, `.reason(..)`.
    pub fn new(at: i64, actor: Actor, action: &str, target: &str) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            at,
            actor,
            action: action.to_owned(),
            target: target.to_owned(),
            workspace_id: None,
            before: Value::Null,
            after: Value::Null,
            reason: None,
        }
    }

    /// The Workspace concerned (`None`: a global change).
    pub fn workspace(mut self, workspace_id: Option<&str>) -> Self {
        self.workspace_id = workspace_id.map(str::to_owned);
        self
    }

    /// Value before and after the change.
    pub fn change(mut self, before: Value, after: Value) -> Self {
        self.before = before;
        self.after = after;
        self
    }

    pub fn reason(mut self, reason: Option<String>) -> Self {
        self.reason = reason;
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRow {
    pub scope: String,
    pub sort: String,
    pub entry: AuditEntry,
}

impl Entity for AuditRow {
    const TABLE: &'static str = "audit_entry";
    const INDEXES: &'static [Index] = &[AUDIT_BY_TIME];
    fn key(&self) -> Key {
        Key::new(&self.scope, &self.sort)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == AUDIT_BY_TIME).then(|| Key::new(ALL, &self.sort))
    }
}

fn row(entry: &AuditEntry) -> AuditRow {
    AuditRow {
        scope: entry
            .workspace_id
            .clone()
            .unwrap_or_else(|| GLOBAL.to_owned()),
        sort: format!("{:012}#{}", entry.at.max(0), entry.id),
        entry: entry.clone(),
    }
}

/// Which entries to list.
#[derive(Debug, Clone)]
pub struct AuditQuery {
    workspace_id: Option<String>,
    limit: usize,
    cursor: Option<String>,
}

impl AuditQuery {
    pub fn all(limit: usize) -> Self {
        Self {
            workspace_id: None,
            limit,
            cursor: None,
        }
    }

    pub fn workspace(workspace_id: &str, limit: usize) -> Self {
        Self {
            workspace_id: Some(workspace_id.to_owned()),
            limit,
            cursor: None,
        }
    }

    /// Continue after a `next` cursor of the same list.
    pub fn after(mut self, cursor: String) -> Self {
        self.cursor = Some(cursor);
        self
    }
}

#[derive(Debug, Clone)]
pub struct AuditPage {
    pub items: Vec<AuditEntry>,
    /// Opaque; `None` on the last page.
    pub next: Option<String>,
}

#[derive(Clone)]
pub struct AuditLog {
    db: Db,
}

impl AuditLog {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn record(&self, entry: &AuditEntry) -> Result<(), Error> {
        self.db
            .table::<AuditRow>()
            .put_if_absent(&row(entry))
            .await?;
        Ok(())
    }

    /// Adds `entry` to `tx`, so it is written only if the audited change is.
    pub fn stage(&self, tx: Transaction, entry: &AuditEntry) -> Transaction {
        tx.put_if_absent(&row(entry))
    }

    pub async fn list(&self, q: &AuditQuery) -> Result<AuditPage, Error> {
        let mut query = match &q.workspace_id {
            Some(ws) => Query::partition(ws.clone()),
            None => Query::index(AUDIT_BY_TIME, ALL),
        }
        .reverse()
        .limit(q.limit.clamp(1, MAX_LIMIT));
        if let Some(c) = &q.cursor {
            let raw = URL_SAFE_NO_PAD
                .decode(c)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .ok_or(Error::InvalidCursor)?;
            query = query.after(Cursor::from_string(raw));
        }
        let page = self
            .db
            .table::<AuditRow>()
            .query(query)
            .await
            .map_err(|e| match e {
                infra_db::Error::Invalid(_) if q.cursor.is_some() => Error::InvalidCursor,
                e => Error::Storage(e),
            })?;
        Ok(AuditPage {
            items: page.items.into_iter().map(|r| r.entry).collect(),
            next: page.next.map(|c| URL_SAFE_NO_PAD.encode(c.as_str())),
        })
    }
}
