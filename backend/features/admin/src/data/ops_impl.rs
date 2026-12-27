//! Flag, audit and health repositories over the shared modules
//! (`infra-flags`, `infra-audit`, `infra-health`), which own their tables.

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog, AuditQuery};
use infra_clock::SharedClock;
use infra_db::{Db, Error as DbError, Transaction};
use infra_flags::{FlagStore, Scope};
use infra_health::HealthCounters;

use crate::domain::entities::directory::{Page, PageRequest};
use crate::domain::entities::ops::{AuditItem, FlagSetting, HealthDay, Operator};
use crate::domain::repositories::{
    AuditRepository, FlagChange, FlagRepository, HealthRepository, OpsError,
};

/// Flag store plus the audit log, so a change and its entry are one
/// transaction.
pub struct SharedFlags {
    db: Db,
    store: FlagStore,
    log: AuditLog,
}

impl SharedFlags {
    pub fn new(db: Db) -> Self {
        Self {
            store: FlagStore::new(db.clone()),
            log: AuditLog::new(db.clone()),
            db,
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

    async fn set_audited(
        &self,
        change: &FlagChange<'_>,
        audit: &(dyn Fn(Option<bool>) -> Option<AuditItem> + Send + Sync),
    ) -> Result<Option<bool>, OpsError> {
        let scope = match change.workspace_id {
            None => Scope::Global,
            Some(ws) => Scope::Workspace(ws.to_owned()),
        };
        for _ in 0..VERSION_RETRIES {
            let staged = self
                .store
                .stage_set(
                    Transaction::new(),
                    change.name,
                    &scope,
                    change.enabled,
                    change.now,
                    change.by,
                )
                .await
                .map_err(flag_err)?;
            let Some(item) = audit(staged.before) else {
                // Nothing to audit means nothing changed (clear of an unset value).
                return Ok(staged.before);
            };
            let tx = self.log.stage(staged.tx, &entry(item));
            match self.db.transact(tx).await {
                Ok(()) => return Ok(staged.before),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(OpsError::Storage(e.to_string())),
            }
        }
        Err(OpsError::Storage("flag update kept conflicting".to_owned()))
    }
}

/// Retries of a flag change when a parallel write won the race.
const VERSION_RETRIES: usize = 3;

fn entry(i: AuditItem) -> AuditEntry {
    AuditEntry::new(
        i.at,
        Actor::new(i.actor.id, i.actor.email),
        &i.action,
        &i.target,
    )
    .workspace(i.workspace_id.as_deref())
    .change(i.before, i.after)
    .reason(i.reason)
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

    /// `dead_letter`: the SQS dead-letter queues exist, but their depth is
    /// not read yet (CloudWatch `ApproximateNumberOfMessagesVisible`).
    /// Remove a counter here once something feeds it.
    fn not_connected(&self) -> Vec<String> {
        vec![infra_health::counters::DEAD_LETTER.to_owned()]
    }

    fn known_counters(&self) -> Vec<String> {
        infra_health::counters::ALL
            .iter()
            .map(|c| (*c).to_owned())
            .collect()
    }
}
