//! List or search users. The search box takes either an exact user id
//! (opaque internal id, no format assumed) or the start of the email
//! (case-insensitive). A query without `@` is tried as an id first.

use crate::domain::entities::directory::{Page, PageRequest, UserSummary};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

pub async fn search_users(
    repo: &dyn DirectoryRepository,
    query: &str,
    page: &PageRequest,
) -> Result<Page<UserSummary>, DirectoryError> {
    let query = query.trim();
    if !query.is_empty()
        && !query.contains('@')
        && page.cursor.is_none()
        && let Some(found) = repo.user(query).await?
    {
        return Ok(Page {
            items: vec![found],
            next: None,
        });
    }
    repo.users(&query.to_lowercase(), page).await
}
