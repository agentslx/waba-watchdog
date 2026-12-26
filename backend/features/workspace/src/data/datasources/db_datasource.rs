//! Tables of the `workspace` feature (tables API, ADR-0002).
//!
//! - `user_profile`: one item per user (key: user id).
//! - `workspace`: one item per Workspace (key: workspace id).
//! - `member`: child of its Workspace (key: workspace id / user id); index
//!   `members_by_user` (user id / workspace id) lists a user's Workspaces.

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

pub const MEMBERS_BY_USER: Index = Index::new("members_by_user");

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
    fn key(&self) -> Key {
        Key::single(&self.user_id)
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
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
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
