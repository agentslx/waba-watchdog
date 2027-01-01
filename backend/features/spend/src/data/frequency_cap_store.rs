//! Frequency-Cap Failure counts (ticket 33) over the tables API.
//!
//! - `frequency_cap_failure`: one marker per counted failed status
//!   (`<workspace>` / `<wamid>`), kept 7 days so a redelivered status is
//!   counted once.
//! - `frequency_cap_window_count`: atomic counter per WABA and fixed
//!   15-minute window (`<workspace>` / `<waba_id>#<window_start>`), kept
//!   2 days for cleanup.

use async_trait::async_trait;
use infra_db::{Db, Entity, Key, Transaction};
use serde::{Deserialize, Serialize};
use shared_entities::frequency_cap::window_start;

use crate::domain::frequency_cap::FrequencyCapStore;
use crate::domain::repositories::RepoError;

const FAILURE_TTL_SECS: i64 = 7 * 86_400;
const WINDOW_TTL_SECS: i64 = 2 * 86_400;

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyCapFailureRow {
    pub workspace_id: String,
    pub wamid: String,
    pub at: i64,
}

impl FrequencyCapFailureRow {
    pub fn key_of(workspace_id: &str, wamid: &str) -> Key {
        Key::new(workspace_id, wamid)
    }
}

impl Entity for FrequencyCapFailureRow {
    const TABLE: &'static str = "frequency_cap_failure";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.wamid)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.at + FAILURE_TTL_SECS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyCapWindowRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub window_start: i64,
    pub count: i64,
}

impl FrequencyCapWindowRow {
    pub fn key_of(workspace_id: &str, waba_id: &str, window_start: i64) -> Key {
        Key::new(
            workspace_id,
            format!("{waba_id}#{:010}", window_start.max(0)),
        )
    }
}

impl Entity for FrequencyCapWindowRow {
    const TABLE: &'static str = "frequency_cap_window_count";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.waba_id, self.window_start)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.window_start + WINDOW_TTL_SECS)
    }
}

#[derive(Clone)]
pub struct DbFrequencyCapStore {
    db: Db,
}

impl DbFrequencyCapStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl FrequencyCapStore for DbFrequencyCapStore {
    async fn count_failure(
        &self,
        workspace_id: &str,
        waba_id: &str,
        wamid: &str,
        at: i64,
    ) -> Result<Option<i64>, RepoError> {
        let start = window_start(at);
        let marker = FrequencyCapFailureRow {
            workspace_id: workspace_id.to_owned(),
            wamid: wamid.to_owned(),
            at,
        };
        let seed = FrequencyCapWindowRow {
            workspace_id: workspace_id.to_owned(),
            waba_id: waba_id.to_owned(),
            window_start: start,
            count: 0,
        };
        // The marker and the increment are one write: a redelivered status
        // fails on the marker and does not count again.
        match self
            .db
            .transact(
                Transaction::new()
                    .put_if_absent(&marker)
                    .add(&seed, "count", 1),
            )
            .await
        {
            Ok(()) => {}
            Err(infra_db::Error::ConditionFailed) => return Ok(None),
            Err(e) => return Err(storage(e)),
        }
        // The marker and the increment are committed; only the read-back
        // failed. Release the marker so a retry counts and publishes this
        // message again (mirrors the publish-failure path); otherwise the
        // marker would make the retry a no-op and the count would never be
        // published.
        let row = match self
            .db
            .table::<FrequencyCapWindowRow>()
            .get(&FrequencyCapWindowRow::key_of(workspace_id, waba_id, start))
            .await
        {
            Ok(row) => row,
            Err(e) => {
                let _ = self.forget_failure(workspace_id, wamid).await;
                return Err(storage(e));
            }
        };
        Ok(Some(row.map_or(1, |r| r.count)))
    }

    async fn forget_failure(&self, workspace_id: &str, wamid: &str) -> Result<(), RepoError> {
        self.db
            .table::<FrequencyCapFailureRow>()
            .delete(&FrequencyCapFailureRow::key_of(workspace_id, wamid))
            .await
            .map_err(storage)
    }
}
