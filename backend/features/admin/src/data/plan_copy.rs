//! Table `admin_workspace_plan`: admin's local copy of each Workspace's
//! Plan from billing's `entitlements.changed` (backend `CLAUDE.md`: keep
//! the latest `changed_at`). One item per Workspace, key = workspace id.

use async_trait::async_trait;
use infra_db::{Db, Entity, Error as DbError, Index, Key};
use serde::{Deserialize, Serialize};
use shared_entities::entitlements::PlanId;

use crate::domain::entities::directory::PlanCopy;
use crate::domain::repositories::{DirectoryError, PlanCopyRepository};

/// Retries when another delivery wrote the same item first.
const VERSION_RETRIES: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanCopyRow {
    pub workspace_id: String,
    pub plan: PlanId,
    pub trial_ends_at: Option<i64>,
    pub changed_at: i64,
}

impl Entity for PlanCopyRow {
    const TABLE: &'static str = "admin_workspace_plan";
    const INDEXES: &'static [Index] = &[];
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
    fn index_key(&self, _: &Index) -> Option<Key> {
        None
    }
}

fn storage(e: DbError) -> DirectoryError {
    DirectoryError::Storage(e.to_string())
}

#[derive(Clone)]
pub struct DbPlanCopies {
    db: Db,
}

impl DbPlanCopies {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn get(&self, workspace_id: &str) -> Result<Option<PlanCopy>, DirectoryError> {
        Ok(self
            .db
            .table::<PlanCopyRow>()
            .get(&Key::single(workspace_id))
            .await
            .map_err(storage)?
            .map(|r| PlanCopy {
                workspace_id: r.workspace_id,
                plan: r.plan,
                trial_ends_at: r.trial_ends_at,
                changed_at: r.changed_at,
            }))
    }
}

#[async_trait]
impl PlanCopyRepository for DbPlanCopies {
    async fn record(&self, copy: &PlanCopy) -> Result<(), DirectoryError> {
        let table = self.db.table::<PlanCopyRow>();
        let row = PlanCopyRow {
            workspace_id: copy.workspace_id.clone(),
            plan: copy.plan,
            trial_ends_at: copy.trial_ends_at,
            changed_at: copy.changed_at,
        };
        for _ in 0..VERSION_RETRIES {
            let written = match table.get_versioned(&row.key()).await.map_err(storage)? {
                Some(current) if current.item.changed_at > row.changed_at => return Ok(()),
                Some(current) => table.put_if_version(&row, &current.version).await,
                None => table.put_if_absent(&row).await,
            };
            match written {
                Ok(_) => return Ok(()),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(DirectoryError::Storage(
            "plan copy update kept conflicting".to_owned(),
        ))
    }
}
