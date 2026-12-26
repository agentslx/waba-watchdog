//! List or search users. The search box takes either a user id (`user_...`,
//! Clerk's id format, exact) or the start of the email (case-insensitive).

use crate::domain::entities::directory::{Page, PageRequest, UserSummary};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

const USER_ID_PREFIX: &str = "user_";

pub async fn search_users(
    repo: &dyn DirectoryRepository,
    query: &str,
    page: &PageRequest,
) -> Result<Page<UserSummary>, DirectoryError> {
    let query = query.trim();
    if query.starts_with(USER_ID_PREFIX) {
        if page.cursor.is_some() {
            return Ok(Page::empty());
        }
        let found = repo.user(query).await?;
        return Ok(Page {
            items: found.into_iter().collect(),
            next: None,
        });
    }
    repo.users(&query.to_lowercase(), page).await
}
