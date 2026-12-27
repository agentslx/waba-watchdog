//! Read model of users, Workspaces and Members for other features (the
//! `admin` Lambda). The `workspace` feature owns these tables; readers use
//! this module instead of declaring the rows themselves, so table names,
//! keys and indexes stay in one place.
//!
//! Every read is a get by key or a query of one partition of a declared
//! index (ADR-0002), never a scan. Cursors are opaque strings (base64url of
//! the tables API cursor), safe to hand to an API client.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::{StreamExt, TryStreamExt, stream};
use infra_db::{Cursor, Db, Error as DbError, Page, Query};

use crate::data::datasources::db_datasource::{
    ALL, MEMBERS_BY_USER, MemberRow, PROFILES_BY_EMAIL, UserProfileRow, WORKSPACES_BY_CREATED,
    WorkspaceRow, user_key, workspace_key,
};

/// Most Members returned for one Workspace or user.
const MAX_MEMBERS: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct UserEntry {
    pub id: String,
    pub email: String,
    pub language: Option<String>,
    pub workspace_id: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceEntry {
    pub id: String,
    pub timezone: String,
    pub currency: String,
    pub onboarding_completed: bool,
    pub created_at: i64,
    pub owner_id: String,
    /// `None` when the owner's profile is missing.
    pub owner_email: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemberEntry {
    pub workspace_id: String,
    pub user_id: String,
    pub email: Option<String>,
    pub role: String,
    pub joined_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirectoryPage<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    #[error("invalid cursor")]
    InvalidCursor,
    #[error("storage error: {0}")]
    Storage(String),
}

fn storage(e: DbError) -> DirectoryError {
    match e {
        DbError::Invalid(_) => DirectoryError::InvalidCursor,
        e => DirectoryError::Storage(e.to_string()),
    }
}

fn encode(c: Cursor) -> String {
    URL_SAFE_NO_PAD.encode(c.as_str())
}

fn decode(c: &str) -> Result<Cursor, DirectoryError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(c)
        .map_err(|_| DirectoryError::InvalidCursor)?;
    String::from_utf8(bytes)
        .map(Cursor::from_string)
        .map_err(|_| DirectoryError::InvalidCursor)
}

fn paged(q: Query, limit: usize, cursor: Option<&str>) -> Result<Query, DirectoryError> {
    let q = q.limit(limit);
    Ok(match cursor {
        Some(c) => q.after(decode(c)?),
        None => q,
    })
}

fn user_entry(p: UserProfileRow) -> UserEntry {
    UserEntry {
        id: p.user_id,
        email: p.email,
        language: p.language,
        workspace_id: p.workspace_id,
        created_at: p.created_at,
    }
}

/// Owner / Member email lookups run this many gets at a time (order kept).
const LOOKUP_CONCURRENCY: usize = 10;

#[derive(Clone)]
pub struct Directory {
    db: Db,
}

impl Directory {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// All Workspaces, newest first.
    pub async fn workspaces(
        &self,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<DirectoryPage<WorkspaceEntry>, DirectoryError> {
        let q = paged(
            Query::index(WORKSPACES_BY_CREATED, ALL).reverse(),
            limit,
            cursor,
        )?;
        let Page { items, next } = self
            .db
            .table::<WorkspaceRow>()
            .query(q)
            .await
            .map_err(storage)?;
        let items = stream::iter(items)
            .map(|row| self.with_owner(row))
            .buffered(LOOKUP_CONCURRENCY)
            .try_collect()
            .await?;
        Ok(DirectoryPage {
            items,
            next: next.map(encode),
        })
    }

    pub async fn workspace(&self, id: &str) -> Result<Option<WorkspaceEntry>, DirectoryError> {
        let row = self
            .db
            .table::<WorkspaceRow>()
            .get(&workspace_key(id))
            .await
            .map_err(storage)?;
        match row {
            Some(row) => Ok(Some(self.with_owner(row).await?)),
            None => Ok(None),
        }
    }

    /// Users whose email starts with `email_prefix` (lowercase; empty = all),
    /// in email order.
    pub async fn users(
        &self,
        email_prefix: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<DirectoryPage<UserEntry>, DirectoryError> {
        let mut q = Query::index(PROFILES_BY_EMAIL, ALL);
        if !email_prefix.is_empty() {
            q = q.prefix(email_prefix);
        }
        let Page { items, next } = self
            .db
            .table::<UserProfileRow>()
            .query(paged(q, limit, cursor)?)
            .await
            .map_err(storage)?;
        Ok(DirectoryPage {
            items: items.into_iter().map(user_entry).collect(),
            next: next.map(encode),
        })
    }

    pub async fn user(&self, id: &str) -> Result<Option<UserEntry>, DirectoryError> {
        let row = self
            .db
            .table::<UserProfileRow>()
            .get(&user_key(id))
            .await
            .map_err(storage)?;
        Ok(row.map(user_entry))
    }

    /// Members of one Workspace (at most 100), with their email.
    pub async fn members(&self, workspace_id: &str) -> Result<Vec<MemberEntry>, DirectoryError> {
        let rows = self
            .db
            .table::<MemberRow>()
            .query(Query::partition(workspace_id).limit(MAX_MEMBERS))
            .await
            .map_err(storage)?
            .items;
        self.member_entries(rows).await
    }

    /// Workspaces a user belongs to (at most 100).
    pub async fn memberships(&self, user_id: &str) -> Result<Vec<MemberEntry>, DirectoryError> {
        let rows = self
            .db
            .table::<MemberRow>()
            .query(Query::index(MEMBERS_BY_USER, user_id).limit(MAX_MEMBERS))
            .await
            .map_err(storage)?
            .items;
        self.member_entries(rows).await
    }

    async fn member_entries(
        &self,
        rows: Vec<MemberRow>,
    ) -> Result<Vec<MemberEntry>, DirectoryError> {
        stream::iter(rows)
            .map(|m| async move {
                let email = self.user(&m.user_id).await?.map(|u| u.email);
                Ok::<_, DirectoryError>(MemberEntry {
                    workspace_id: m.workspace_id,
                    user_id: m.user_id,
                    email,
                    role: m.role,
                    joined_at: m.joined_at,
                })
            })
            .buffered(LOOKUP_CONCURRENCY)
            .try_collect()
            .await
    }

    async fn with_owner(&self, row: WorkspaceRow) -> Result<WorkspaceEntry, DirectoryError> {
        let owner_email = self.user(&row.created_by).await?.map(|u| u.email);
        Ok(WorkspaceEntry {
            id: row.workspace_id,
            timezone: row.timezone,
            currency: row.currency,
            onboarding_completed: row.onboarding_completed,
            created_at: row.created_at,
            owner_id: row.created_by,
            owner_email,
        })
    }
}
