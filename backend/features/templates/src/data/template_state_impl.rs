//! `TemplateStateRepository` over the tables API and the
//! `ReclassificationPublisher` over the event bus.

use std::sync::Arc;

use async_trait::async_trait;
use infra_db::{Cursor, Db, Error as DbError, Query, Transaction};
use infra_event_bus::{Envelope, EventBus};
use shared_entities::reclassification::{self, ReclassificationDetected, event_types};

use crate::data::datasources::template_state_datasource::{
    FLAGGED_TEMPLATES, TemplateObservationRow, TemplateRevisionRow, TemplateStateRow,
};
use crate::domain::entities::appeal_pack::ObservationFact;
use crate::domain::entities::template_state::{
    AppliedReclassification, Change, Detection, ObservedTemplate, Revision, TemplateRecord,
    normalize_category,
};
use crate::domain::repositories::{
    ReclassificationPublisher, StoreError, TemplatePage, TemplateStateRepository,
};

/// Templates per list page.
const PAGE_SIZE: usize = 100;
/// Most revisions one history read returns.
const MAX_REVISIONS: usize = 500;

fn storage(e: impl std::fmt::Display) -> StoreError {
    StoreError::Storage(e.to_string())
}

fn state_row(workspace_id: &str, r: &TemplateRecord) -> TemplateStateRow {
    TemplateStateRow {
        workspace_id: workspace_id.to_owned(),
        waba_id: r.waba_id.clone(),
        template_id: r.template_id.clone(),
        name: r.name.clone(),
        language: r.language.clone(),
        status: r.status.clone(),
        category: r.category.clone(),
        correct_category: r.correct_category.clone(),
        applies_at: r.applies_at,
        components: r.components.clone(),
        content_sha256: r.content_sha256.clone(),
        revision: r.revision,
        first_seen_at: r.first_seen_at,
        observed_at: r.observed_at,
        impending_since: r.impending_since,
        applied_from: r.applied.as_ref().and_then(|a| a.from.clone()),
        applied_to: r.applied.as_ref().map(|a| a.to.clone()),
        applied_at: r.applied.as_ref().map(|a| a.at),
        flag: r.flag().map(|f| f.as_str().to_owned()),
    }
}

fn record(row: TemplateStateRow) -> TemplateRecord {
    let applied = match (row.applied_to, row.applied_at) {
        (Some(to), Some(at)) => Some(AppliedReclassification {
            from: row.applied_from,
            to,
            at,
        }),
        _ => None,
    };
    TemplateRecord {
        waba_id: row.waba_id,
        template_id: row.template_id,
        name: row.name,
        language: row.language,
        status: row.status,
        category: row.category,
        correct_category: row.correct_category,
        applies_at: row.applies_at,
        components: row.components,
        content_sha256: row.content_sha256,
        revision: row.revision,
        first_seen_at: row.first_seen_at,
        observed_at: row.observed_at,
        impending_since: row.impending_since,
        applied,
    }
}

fn revision_row(workspace_id: &str, r: &Revision) -> TemplateRevisionRow {
    TemplateRevisionRow {
        workspace_id: workspace_id.to_owned(),
        template_id: r.template_id.clone(),
        revision: r.revision,
        observed_at: r.observed_at,
        changes: r.changes.iter().map(|c| c.as_str().to_owned()).collect(),
        previous_category: r.previous_category.clone(),
        status: r.status.clone(),
        category: r.category.clone(),
        correct_category: r.correct_category.clone(),
        components: r.components.clone(),
    }
}

fn revision(row: TemplateRevisionRow) -> Revision {
    Revision {
        template_id: row.template_id,
        revision: row.revision,
        observed_at: row.observed_at,
        changes: row
            .changes
            .iter()
            .filter_map(|c| Change::parse(c))
            .collect(),
        previous_category: row.previous_category,
        status: row.status,
        category: row.category,
        correct_category: row.correct_category,
        components: row.components,
    }
}

#[derive(Clone)]
pub struct DbTemplateStates {
    db: Db,
}

impl DbTemplateStates {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl TemplateStateRepository for DbTemplateStates {
    async fn get(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Option<TemplateRecord>, StoreError> {
        Ok(self
            .db
            .table::<TemplateStateRow>()
            .get(&TemplateStateRow::key_of(workspace_id, template_id))
            .await
            .map_err(storage)?
            .map(record))
    }

    async fn save(&self, workspace_id: &str, d: &Detection) -> Result<(), StoreError> {
        let tx = Transaction::new()
            .put_if_absent(&revision_row(workspace_id, &d.revision))
            .put(&state_row(workspace_id, &d.record));
        match self.db.transact(tx).await {
            Ok(()) => Ok(()),
            Err(DbError::ConditionFailed) => Err(StoreError::Conflict),
            Err(e) => Err(storage(e)),
        }
    }

    async fn note_observation(
        &self,
        workspace_id: &str,
        o: &ObservedTemplate,
        now: i64,
    ) -> Result<bool, StoreError> {
        let category = normalize_category(o.category.as_deref());
        let correct = normalize_category(o.correct_category.as_deref())
            .filter(|c| Some(c) != category.as_ref());
        let row = TemplateObservationRow {
            workspace_id: workspace_id.to_owned(),
            waba_id: o.waba_id.clone(),
            template_id: o.template_id.clone(),
            category,
            correct_category: correct,
            observed_at: o.observed_at,
            recorded_at: now,
        };
        match self
            .db
            .table::<TemplateObservationRow>()
            .put_if_absent(&row)
            .await
        {
            Ok(_) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }

    async fn list(
        &self,
        workspace_id: &str,
        flagged_only: bool,
        cursor: Option<String>,
    ) -> Result<TemplatePage, StoreError> {
        let mut query = if flagged_only {
            Query::index(FLAGGED_TEMPLATES, workspace_id)
        } else {
            Query::partition(workspace_id)
        }
        .limit(PAGE_SIZE);
        if let Some(c) = cursor {
            query = query.after(Cursor::from_string(c));
        }
        let page = self
            .db
            .table::<TemplateStateRow>()
            .query(query)
            .await
            .map_err(storage)?;
        Ok((
            page.items.into_iter().map(record).collect(),
            page.next.map(|c| c.as_str().to_owned()),
        ))
    }

    async fn history(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Vec<Revision>, StoreError> {
        let page = self
            .db
            .table::<TemplateRevisionRow>()
            .query(
                Query::partition(workspace_id)
                    .prefix(TemplateRevisionRow::prefix_of(template_id))
                    .reverse()
                    .limit(MAX_REVISIONS),
            )
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().map(revision).collect())
    }

    async fn observations(
        &self,
        workspace_id: &str,
        template_id: &str,
    ) -> Result<Vec<ObservationFact>, StoreError> {
        let page = self
            .db
            .table::<TemplateObservationRow>()
            .query(
                Query::partition(workspace_id)
                    .prefix(TemplateObservationRow::prefix_of(template_id))
                    .limit(MAX_REVISIONS),
            )
            .await
            .map_err(storage)?;
        Ok(page
            .items
            .into_iter()
            .map(|o| ObservationFact {
                category: o.category,
                correct_category: o.correct_category,
                observed_at: o.observed_at,
            })
            .collect())
    }
}

#[derive(Clone)]
pub struct BusReclassifications {
    bus: Arc<dyn EventBus>,
}

impl BusReclassifications {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl ReclassificationPublisher for BusReclassifications {
    async fn publish(&self, s: &ReclassificationDetected) -> Result<(), StoreError> {
        let e = Envelope::new(
            event_types::RECLASSIFICATION_DETECTED,
            reclassification::VERSION,
            s.detected_at,
            s,
        )
        .map_err(storage)?
        .with_id(s.event_id())
        .workspace(&s.workspace_id);
        self.bus.publish(&e).await.map_err(storage)
    }
}
