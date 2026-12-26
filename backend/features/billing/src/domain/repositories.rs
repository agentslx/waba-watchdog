use async_trait::async_trait;
use shared_entities::entitlements::EntitlementsChanged;

use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::usage::Usage;

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

/// One read-modify-write step: returns `true` when it changed the state.
pub type Change<'a> = &'a (dyn Fn(&mut PlanState) -> bool + Send + Sync);

/// Plan state per Workspace.
#[async_trait]
pub trait PlanStateRepository: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Result<Option<PlanState>, StorageError>;

    /// Stores `state` unless the Workspace already has one. Returns the
    /// stored state and whether this call created it.
    async fn create_if_absent(&self, state: &PlanState) -> Result<(PlanState, bool), StorageError>;

    /// Applies `change` with optimistic concurrency (retries on conflict).
    /// Returns the new state when `change` changed something.
    async fn update(
        &self,
        workspace_id: &str,
        change: Change<'_>,
    ) -> Result<Option<PlanState>, StorageError>;

    /// Workspaces whose recorded trial ended at or before `now`, at most
    /// `limit`, oldest end first.
    async fn overdue_trials(&self, now: i64, limit: usize) -> Result<Vec<PlanState>, StorageError>;
}

/// Usage counters, filled by the domains that own the facts.
#[async_trait]
pub trait UsageRepository: Send + Sync {
    /// Usage of `workspace_id`; monthly counters of `period` (`YYYY-MM`).
    async fn usage(&self, workspace_id: &str, period: &str) -> Result<Usage, StorageError>;
}

/// Announces Entitlement changes (`entitlements.changed`).
#[async_trait]
pub trait EntitlementsPublisher: Send + Sync {
    /// Same change, same event id: safe to repeat.
    async fn publish(&self, change: &EntitlementsChanged) -> Result<(), StorageError>;
}

/// The caller's Workspace, as the `workspace` domain knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerWorkspace {
    pub workspace_id: String,
    /// Unix seconds.
    pub created_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    /// `workspace` refused the caller (401/403) with this error code.
    #[error("refused: {code}")]
    Refused { status: u16, code: String },
    #[error("workspace directory unavailable: {0}")]
    Unavailable(String),
}

#[async_trait]
pub trait WorkspaceDirectory: Send + Sync {
    /// Resolves (and on first call provisions) the Workspace of the user
    /// holding `bearer_token`.
    async fn caller_workspace(&self, bearer_token: &str)
    -> Result<CallerWorkspace, DirectoryError>;
}
