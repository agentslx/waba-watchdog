use async_trait::async_trait;
use shared_entities::workspace::WorkspaceCreated;
use shared_entities::{User, UserId};

use crate::domain::entities::profile::{Language, Profile};
use crate::domain::entities::workspace::{SettingsPatch, WorkspaceId, WorkspaceSettings};

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

#[derive(Debug)]
pub enum CreateOutcome {
    Created(Box<Profile>),
    /// Another request created this user's profile first.
    AlreadyExists,
}

/// Users, their Workspace and Member records.
#[async_trait]
pub trait ProfileRepository: Send + Sync {
    async fn find(&self, user_id: &UserId) -> Result<Option<Profile>, StorageError>;

    /// Creates profile + Workspace + owner Member all-or-nothing, only if the
    /// user has no profile yet.
    async fn create_with_owner_workspace(
        &self,
        user: &User,
        settings: WorkspaceSettings,
        now: i64,
    ) -> Result<CreateOutcome, StorageError>;

    /// Applies `patch` to the stored settings (read-modify-write with a
    /// version check, so parallel patches of other fields are kept) and
    /// returns the settings as written.
    async fn update_settings(
        &self,
        workspace_id: &WorkspaceId,
        patch: &SettingsPatch,
    ) -> Result<WorkspaceSettings, StorageError>;

    async fn save_language(&self, user_id: &UserId, language: Language)
    -> Result<(), StorageError>;
}

/// Feature flags the app may read, effective for one Workspace.
#[async_trait]
pub trait FeatureFlags: Send + Sync {
    /// Client-visible catalog flags with their effective value, in catalog
    /// order. Never fails: a read error gives the catalog's safe fallback.
    async fn client_features(&self, workspace_id: &WorkspaceId) -> Vec<(&'static str, bool)>;
}

/// Announces Workspace lifecycle facts to other domains (event bus).
#[async_trait]
pub trait WorkspaceEvents: Send + Sync {
    async fn workspace_created(&self, event: &WorkspaceCreated) -> Result<(), StorageError>;
}
