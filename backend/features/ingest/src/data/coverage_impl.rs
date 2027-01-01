//! `CoverageWatermarks` over the tables API (`coverage_watermark`): one row
//! per (WABA, data kind, writer).

use async_trait::async_trait;
use infra_db::{Db, Entity, Query};

use crate::data::datasources::db_datasource::CoverageMarkRow;
use crate::data::repository_impl::repo_err;
use crate::domain::entities::connection::DataMode;
use crate::domain::entities::coverage_watermark::{CoverageMarks, DataKind, PushMark};
use crate::domain::repositories::{CoverageWatermarks, RepositoryError};

const PUSH: &str = "push";
const POLL: &str = "poll";

/// The `poll` mark row for one (WABA, data kind). Shared with the Webhook ->
/// Polling handoff so both writers keep the same row contract.
pub(crate) fn polled_row(waba_id: &str, kind: DataKind, at: i64) -> CoverageMarkRow {
    CoverageMarkRow {
        waba_id: waba_id.to_owned(),
        kind: kind.as_str().to_owned(),
        writer: POLL.to_owned(),
        source: DataMode::Polling.as_str().to_owned(),
        at,
        last_event_at: None,
    }
}

#[derive(Clone)]
pub struct DbCoverageWatermarks {
    db: Db,
}

impl DbCoverageWatermarks {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Removes every mark of the WABA (its connection is removed).
    pub async fn forget(&self, waba_id: &str) -> Result<(), RepositoryError> {
        let table = self.db.table::<CoverageMarkRow>();
        let page = table
            .query(Query::partition(waba_id))
            .await
            .map_err(repo_err)?;
        for row in page.items {
            table.delete(&row.key()).await.map_err(repo_err)?;
        }
        Ok(())
    }

    async fn put(&self, row: CoverageMarkRow) -> Result<(), RepositoryError> {
        self.db
            .table::<CoverageMarkRow>()
            .put(&row)
            .await
            .map(|_| ())
            .map_err(repo_err)
    }
}

#[async_trait]
impl CoverageWatermarks for DbCoverageWatermarks {
    async fn marks(&self, waba_id: &str, kind: DataKind) -> Result<CoverageMarks, RepositoryError> {
        let page = self
            .db
            .table::<CoverageMarkRow>()
            .query(Query::partition(waba_id).prefix(format!("{}#", kind.as_str())))
            .await
            .map_err(repo_err)?;
        let mut marks = CoverageMarks::default();
        for row in page.items {
            match row.writer.as_str() {
                PUSH => {
                    if let (Some(source), Some(last_event_at)) =
                        (DataMode::parse(&row.source), row.last_event_at)
                    {
                        marks.push = Some(PushMark {
                            source,
                            last_event_at,
                            received_at: row.at,
                        });
                    }
                }
                POLL => marks.polled_at = Some(row.at),
                _ => {}
            }
        }
        Ok(marks)
    }

    async fn pushed(
        &self,
        waba_id: &str,
        kind: DataKind,
        source: DataMode,
        event_at: i64,
        received_at: i64,
    ) -> Result<(), RepositoryError> {
        self.put(CoverageMarkRow {
            waba_id: waba_id.to_owned(),
            kind: kind.as_str().to_owned(),
            writer: PUSH.to_owned(),
            source: source.as_str().to_owned(),
            at: received_at,
            last_event_at: Some(event_at),
        })
        .await
    }

    async fn polled(&self, waba_id: &str, kind: DataKind, at: i64) -> Result<(), RepositoryError> {
        self.put(polled_row(waba_id, kind, at)).await
    }
}
