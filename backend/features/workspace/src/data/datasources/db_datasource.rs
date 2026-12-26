//! Tables of the `workspace` feature (tables API, ADR-0002).
//!
//! - `user_profile`: one item per user (key: user id); index
//!   `profiles_by_email` (`all` / email) lists users by email (admin).
//! - `workspace`: one item per Workspace (key: workspace id); index
//!   `workspaces_by_created` (`all` / created_at#id) lists Workspaces newest
//!   first (admin).
//! - `member`: child of its Workspace (key: workspace id / user id); index
//!   `members_by_user` (user id / workspace id) lists a user's Workspaces.
//!
//! The two admin indexes put every item in one index partition (`all`).
//! Fine for an operator-only list at MVP scale; shard the partition (e.g.
//! `all#<n>`) if write volume ever makes it hot. Indexes were added after
//! the first release of the tables: items written before only show up once
//! they are written again (no production data existed then).

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

pub const MEMBERS_BY_USER: Index = Index::new("members_by_user");
pub const PROFILES_BY_EMAIL: Index = Index::new("profiles_by_email");
pub const WORKSPACES_BY_CREATED: Index = Index::new("workspaces_by_created");

/// Index partition holding every item of the admin list indexes.
pub const ALL: &str = "all";

/// Sort key of `workspaces_by_created`: zero-padded so text order is time order.
pub fn created_sort(created_at: i64, workspace_id: &str) -> String {
    format!("{:020}#{workspace_id}", created_at.max(0))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileRow {
    pub user_id: String,
    pub email: String,
    pub language: Option<String>,
    pub workspace_id: String,
    pub created_at: i64,
}

impl Entity for UserProfileRow {
    const TABLE: &'static str = "user_profile";
    const INDEXES: &'static [Index] = &[PROFILES_BY_EMAIL];
    fn key(&self) -> Key {
        Key::single(&self.user_id)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == PROFILES_BY_EMAIL).then(|| Key::new(ALL, &self.email))
    }
}

pub fn user_key(user_id: &str) -> Key {
    Key::single(user_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceRow {
    pub workspace_id: String,
    pub timezone: String,
    pub currency: String,
    /// `default` or `user`.
    pub currency_source: String,
    pub onboarding_completed: bool,
    pub created_by: String,
    pub created_at: i64,
}

impl Entity for WorkspaceRow {
    const TABLE: &'static str = "workspace";
    const INDEXES: &'static [Index] = &[WORKSPACES_BY_CREATED];
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == WORKSPACES_BY_CREATED)
            .then(|| Key::new(ALL, created_sort(self.created_at, &self.workspace_id)))
    }
}

pub fn workspace_key(workspace_id: &str) -> Key {
    Key::single(workspace_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberRow {
    pub workspace_id: String,
    pub user_id: String,
    /// `owner` (more roles later).
    pub role: String,
    pub joined_at: i64,
}

impl Entity for MemberRow {
    const TABLE: &'static str = "member";
    const INDEXES: &'static [Index] = &[MEMBERS_BY_USER];
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.user_id)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == MEMBERS_BY_USER).then(|| Key::new(&self.user_id, &self.workspace_id))
    }
}

pub fn member_key(workspace_id: &str, user_id: &str) -> Key {
    Key::new(workspace_id, user_id)
}
