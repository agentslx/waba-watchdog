use async_trait::async_trait;

use crate::domain::entities::directory::{
    Membership, Page, PageRequest, UserSummary, WorkspaceSummary,
};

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
