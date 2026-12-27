//! Appeal Pack: `AppealDraftRepository` over the tables API and the
//! `AppealDraftQueue` over the event bus (`appeal_pack.draft_requested`,
//! consumed by this Lambda itself).

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Db, Entity, Error as DbError};
use infra_event_bus::{Envelope, EventBus};
use shared_entities::appeal_pack::{self, AppealDraftRequested, event_types};

use crate::data::datasources::appeal_datasource::AppealDraftRow;
use crate::domain::entities::appeal_pack::AppealDraft;
use crate::domain::entities::review::ReviewStatus;
use crate::domain::repositories::{AppealDraftQueue, AppealDraftRepository, StoreError};

/// Drafts are kept this long after they started (past the 60-day window).
const DRAFT_RETENTION_SECS: i64 = 90 * 86_400;

fn storage(e: impl std::fmt::Display) -> StoreError {
    StoreError::Storage(e.to_string())
}

fn written(e: DbError) -> StoreError {
    match e {
        DbError::ConditionFailed => StoreError::Conflict,
        e => storage(e),
    }
}

fn row(d: &AppealDraft) -> AppealDraftRow {
    AppealDraftRow {
        workspace_id: d.workspace_id.clone(),
        template_id: d.template_id.clone(),
        revision: d.revision,
        draft: d.clone(),
        expires_at: d.created_at + DRAFT_RETENTION_SECS,
    }
}

#[derive(Clone)]
pub struct DbAppealDrafts {
    db: Db,
}

impl DbAppealDrafts {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl AppealDraftRepository for DbAppealDrafts {
    async fn get(
        &self,
        workspace_id: &str,
        template_id: &str,
        revision: u32,
    ) -> Result<Option<AppealDraft>, StoreError> {
        Ok(self
            .db
            .table::<AppealDraftRow>()
            .get(&AppealDraftRow::key_of(workspace_id, template_id, revision))
            .await
            .map_err(storage)?
            .map(|r| r.draft))
    }

    async fn create(&self, draft: &AppealDraft) -> Result<(), StoreError> {
        self.db
            .table::<AppealDraftRow>()
            .put_if_absent(&row(draft))
            .await
            .map(|_| ())
            .map_err(written)
    }

    async fn replace(&self, draft: &AppealDraft, from: ReviewStatus) -> Result<(), StoreError> {
        let table = self.db.table::<AppealDraftRow>();
        let row = row(draft);
        let Some(current) = table.get_versioned(&row.key()).await.map_err(storage)? else {
            return Err(StoreError::Conflict);
        };
        if current.item.draft.status != from {
            return Err(StoreError::Conflict);
        }
        table
            .put_if_version(&row, &current.version)
            .await
            .map(|_| ())
            .map_err(written)
    }
}

#[derive(Clone)]
pub struct BusAppealDraftQueue {
    bus: Arc<dyn EventBus>,
    clock: infra_clock::SharedClock,
}

impl BusAppealDraftQueue {
    pub fn new(bus: Arc<dyn EventBus>, clock: infra_clock::SharedClock) -> Self {
        Self { bus, clock }
    }
}

#[async_trait]
impl AppealDraftQueue for BusAppealDraftQueue {
    async fn enqueue(
        &self,
        workspace_id: &str,
        template_id: &str,
        revision: u32,
        draft_id: &str,
    ) -> Result<(), StoreError> {
        let job = AppealDraftRequested {
            workspace_id: workspace_id.to_owned(),
            template_id: template_id.to_owned(),
            revision,
            draft_id: draft_id.to_owned(),
        };
        let e = Envelope::new(
            event_types::APPEAL_DRAFT_REQUESTED,
            appeal_pack::VERSION,
            self.clock.now(),
            &job,
        )
        .map_err(storage)?
        .with_id(format!(
            "{}:{draft_id}",
            event_types::APPEAL_DRAFT_REQUESTED
        ))
        .workspace(workspace_id);
        self.bus.publish(&e).await.map_err(storage)
    }
}
