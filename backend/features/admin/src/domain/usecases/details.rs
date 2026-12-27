//! One Workspace with its Members; one user with their Workspaces.

use crate::domain::entities::directory::{UserDetail, WorkspaceDetail};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

pub async fn workspace_detail(
    repo: &dyn DirectoryRepository,
    id: &str,
) -> Result<Option<WorkspaceDetail>, DirectoryError> {
    let Some(workspace) = repo.workspace(id).await? else {
        return Ok(None);
    };
    let members = repo.members(id).await?;
    Ok(Some(WorkspaceDetail { workspace, members }))
}

pub async fn user_detail(
    repo: &dyn DirectoryRepository,
    id: &str,
) -> Result<Option<UserDetail>, DirectoryError> {
    let Some(user) = repo.user(id).await? else {
        return Ok(None);
    };
    let memberships = repo.memberships(id).await?;
    Ok(Some(UserDetail { user, memberships }))
}
