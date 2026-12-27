//! Member: a user in a Workspace with a role. Only `Owner` exists in the
//! MVP; more roles (e.g. admin, viewer) are added as variants later.

use shared_entities::UserId;

use super::workspace::WorkspaceId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRole {
    Owner,
}

impl MemberRole {
    pub fn as_str(self) -> &'static str {
        match self {
            MemberRole::Owner => "owner",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(MemberRole::Owner),
            _ => None,
        }
    }

    /// May change Workspace settings (timezone, currency, ...).
    pub fn can_manage_workspace(self) -> bool {
        match self {
            MemberRole::Owner => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub workspace_id: WorkspaceId,
    pub user_id: UserId,
    pub role: MemberRole,
    /// Unix seconds.
    pub joined_at: i64,
}
