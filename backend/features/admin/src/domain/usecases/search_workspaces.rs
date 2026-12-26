//! List or search Workspaces. The search box takes either a Workspace id
//! (`ws_...`, exact) or the start of the owner's email (case-insensitive).

use crate::domain::entities::directory::{Page, PageRequest, WorkspaceSummary};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

/// Workspace ids start with this (see the `workspace` feature).
const WORKSPACE_ID_PREFIX: &str = "ws_";

pub async fn search_workspaces(
    repo: &dyn DirectoryRepository,
    query: &str,
    page: &PageRequest,
) -> Result<Page<WorkspaceSummary>, DirectoryError> {
    let query = query.trim();
    if query.is_empty() {
        return repo.workspaces(page).await;
    }
    if query.starts_with(WORKSPACE_ID_PREFIX) {
        if page.cursor.is_some() {
            return Ok(Page::empty());
        }
        let found = repo.workspace(query).await?;
        return Ok(Page {
            items: found.into_iter().collect(),
            next: None,
        });
    }
    // Owner email prefix: page through matching users, one Workspace each
    // (the one they created at sign-up).
    let users = repo.users(&query.to_lowercase(), page).await?;
    let mut items = Vec::with_capacity(users.items.len());
    for user in users.items {
        if let Some(ws) = repo.workspace(&user.workspace_id).await? {
            items.push(ws);
        }
    }
    Ok(Page {
        items,
        next: users.next,
    })
}
