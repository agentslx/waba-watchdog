//! Flag, audit and health repositories over the shared modules
//! (`infra-flags`, `infra-audit`, `infra-health`), which own their tables.

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog, AuditQuery};
use infra_clock::SharedClock;
use infra_db::Db;
use infra_flags::{FlagStore, Scope};
use infra_health::HealthCounters;

use crate::domain::entities::directory::{Page, PageRequest};
use crate::domain::entities::ops::{AuditItem, FlagSetting, HealthDay, Operator};
use crate::domain::repositories::{AuditRepository, FlagRepository, HealthRepository, OpsError};

pub struct SharedFlags {
    store: FlagStore,
}

impl SharedFlags {
    pub fn new(db: Db) -> Self {
        Self {
            store: FlagStore::new(db),
        }
    }
}

fn flag_err(e: infra_flags::Error) -> OpsError {
    match e {
        infra_flags::Error::InvalidName(_) | infra_flags::Error::InvalidScope => {
            OpsError::InvalidFlag
        }
        infra_flags::Error::Storage(e) => OpsError::Storage(e.to_string()),
    }
}

#[async_trait]
impl FlagRepository for SharedFlags {
    async fn list(&self) -> Result<Vec<FlagSetting>, OpsError> {
        Ok(self
            .store
            .list()
            .await
            .map_err(flag_err)?
            .into_iter()
            .map(|s| FlagSetting {
                name: s.name,
                workspace_id: match s.scope {
                    Scope::Global => None,
                    Scope::Workspace(ws) => Some(ws),
                },
                enabled: s.enabled,
                updated_at: s.updated_at,
                updated_by: s.updated_by,
            })
            .collect())
    }

    async fn set(
        &self,
        name: &str,
        workspace_id: Option<&str>,
        enabled: Option<bool>,
        now: i64,
        by: &str,
    ) -> Result<Option<bool>, OpsError> {
        let scope = match workspace_id {
            None => Scope::Global,
            Some(ws) => Scope::Workspace(ws.to_owned()),
        };
        self.store
            .set(name, &scope, enabled, now, by)
            .await
            .map_err(flag_err)
    }
}

pub struct SharedAudit {
    log: AuditLog,
}

impl SharedAudit {
    pub fn new(db: Db) -> Self {
        Self {
            log: AuditLog::new(db),
        }
    }
}

fn audit_err(e: infra_audit::Error) -> OpsError {
    match e {
        infra_audit::Error::InvalidCursor => OpsError::InvalidCursor,
        infra_audit::Error::Storage(e) => OpsError::Storage(e.to_string()),
    }
}

#[async_trait]
impl AuditRepository for SharedAudit {
    async fn record(&self, i: AuditItem) -> Result<(), OpsError> {
        let entry = AuditEntry::new(
            i.at,
            Actor::new(i.actor.id, i.actor.email),
            &i.action,
            &i.target,
        )
        .workspace(i.workspace_id.as_deref())
        .change(i.before, i.after)
        .reason(i.reason);
        self.log.record(&entry).await.map_err(audit_err)
    }

    async fn list(
        &self,
        workspace_id: Option<&str>,
        page: &PageRequest,
    ) -> Result<Page<AuditItem>, OpsError> {
        let mut q = match workspace_id {
            Some(ws) => AuditQuery::workspace(ws, page.limit),
            None => AuditQuery::all(page.limit),
        };
        if let Some(c) = &page.cursor {
            q = q.after(c.clone());
        }
        let found = self.log.list(&q).await.map_err(audit_err)?;
        Ok(Page {
            items: found
                .items
                .into_iter()
                .map(|e| AuditItem {
                    id: e.id,
                    at: e.at,
                    actor: Operator {
                        id: e.actor.id,
                        email: e.actor.email,
                    },
                    action: e.action,
                    target: e.target,
                    workspace_id: e.workspace_id,
                    before: e.before,
                    after: e.after,
                    reason: e.reason,
                })
                .collect(),
            next: found.next,
        })
    }
}

pub struct SharedHealth {
    counters: HealthCounters,
}

impl SharedHealth {
    pub fn new(db: Db, clock: SharedClock) -> Self {
        Self {
            counters: HealthCounters::new(db, clock),
        }
    }
}

#[async_trait]
impl HealthRepository for SharedHealth {
    async fn days(&self, days: usize) -> Result<Vec<HealthDay>, OpsError> {
        Ok(self
            .counters
            .days(days)
            .await
            .map_err(|e| OpsError::Storage(e.to_string()))?
            .into_iter()
            .map(|d| HealthDay {
                day: d.day,
                counts: d.counts,
            })
            .collect())
    }

    fn known_counters(&self) -> Vec<String> {
        infra_health::counters::ALL
            .iter()
            .map(|c| (*c).to_owned())
            .collect()
    }
}
