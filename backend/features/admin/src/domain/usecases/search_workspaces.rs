//! List or search Workspaces. The search box takes either an exact
//! Workspace id (opaque, no format assumed) or the start of the owner's
//! email (case-insensitive). A query without `@` is tried as an id first.

use futures::{StreamExt, TryStreamExt, stream};

use crate::domain::entities::directory::{Page, PageRequest, WorkspaceSummary};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

/// Workspace lookups of one email-search page run this many at a time.
const LOOKUP_CONCURRENCY: usize = 10;

pub async fn search_workspaces(
    repo: &dyn DirectoryRepository,
    query: &str,
    page: &PageRequest,
) -> Result<Page<WorkspaceSummary>, DirectoryError> {
    let query = query.trim();
    if query.is_empty() {
        return repo.workspaces(page).await;
    }
    if !query.contains('@')
        && page.cursor.is_none()
        && let Some(found) = repo.workspace(query).await?
    {
        return Ok(Page {
            items: vec![found],
            next: None,
        });
    }
    // Owner email prefix: page through matching users, one Workspace each
    // (the one they created at sign-up).
    let users = repo.users(&query.to_lowercase(), page).await?;
    let found: Vec<Option<WorkspaceSummary>> = stream::iter(users.items)
        .map(|user| async move { repo.workspace(&user.workspace_id).await })
        .buffered(LOOKUP_CONCURRENCY)
        .try_collect()
        .await?;
    Ok(Page {
        items: found.into_iter().flatten().collect(),
        next: users.next,
    })
}
