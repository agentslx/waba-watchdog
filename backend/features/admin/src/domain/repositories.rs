use async_trait::async_trait;

use crate::domain::entities::directory::{
    Membership, Page, PageRequest, UserSummary, WorkspaceSummary,
};
use crate::domain::entities::ops::{AuditItem, FlagSetting, HealthDay};

#[derive(Debug, thiserror::Error)]
pub enum OpsError {
    /// Flag name or scope not accepted.
    #[error("invalid flag")]
    InvalidFlag,
    #[error("invalid cursor")]
    InvalidCursor,
    #[error("storage error: {0}")]
    Storage(String),
}

/// Feature flag settings (shared flag store).
#[async_trait]
pub trait FlagRepository: Send + Sync {
    /// Every setting, by name, global first.
    async fn list(&self) -> Result<Vec<FlagSetting>, OpsError>;
    /// Sets (`Some`) or clears (`None`) a value; returns the value before.
    async fn set(
        &self,
        name: &str,
        workspace_id: Option<&str>,
        enabled: Option<bool>,
        now: i64,
        by: &str,
    ) -> Result<Option<bool>, OpsError>;
}

/// Shared audit log (also written by other domains, e.g. billing).
#[async_trait]
pub trait AuditRepository: Send + Sync {
    async fn record(&self, item: AuditItem) -> Result<(), OpsError>;
    /// Newest first; one Workspace or all.
    async fn list(
        &self,
        workspace_id: Option<&str>,
        page: &PageRequest,
    ) -> Result<Page<AuditItem>, OpsError>;
}

/// Shared health counters.
#[async_trait]
pub trait HealthRepository: Send + Sync {
    /// Last `days` UTC days, newest first.
    async fn days(&self, days: usize) -> Result<Vec<HealthDay>, OpsError>;
    /// Counters every domain knows (always shown).
    fn known_counters(&self) -> Vec<String>;
}

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    /// The cursor is not one this list handed out.
    #[error("invalid cursor")]
    InvalidCursor,
    #[error("storage error: {0}")]
    Storage(String),
}

/// Read access to users, Workspaces and Members (owned by `workspace`).
/// Every method is a key lookup or one index query, never a scan.
#[async_trait]
pub trait DirectoryRepository: Send + Sync {
    /// All Workspaces, newest first.
    async fn workspaces(
        &self,
        page: &PageRequest,
    ) -> Result<Page<WorkspaceSummary>, DirectoryError>;
    async fn workspace(&self, id: &str) -> Result<Option<WorkspaceSummary>, DirectoryError>;
    async fn members(&self, workspace_id: &str) -> Result<Vec<Membership>, DirectoryError>;

    /// Users whose email starts with `email_prefix` (lowercase, empty = all),
    /// in email order.
    async fn users(
        &self,
        email_prefix: &str,
        page: &PageRequest,
    ) -> Result<Page<UserSummary>, DirectoryError>;
    async fn user(&self, id: &str) -> Result<Option<UserSummary>, DirectoryError>;
    async fn memberships(&self, user_id: &str) -> Result<Vec<Membership>, DirectoryError>;
}
