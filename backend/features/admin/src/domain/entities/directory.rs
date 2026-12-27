//! What an operator sees about Workspaces and users.

use shared_entities::entitlements::PlanId;

/// Whether the Workspace finished the onboarding steps of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onboarding {
    Pending,
    Completed,
}

impl Onboarding {
    pub fn as_str(self) -> &'static str {
        match self {
            Onboarding::Pending => "pending",
            Onboarding::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Owner {
    pub id: String,
    /// `None` when the owner's profile is missing.
    pub email: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceSummary {
    pub id: String,
    pub owner: Owner,
    pub onboarding: Onboarding,
    pub timezone: String,
    pub currency: String,
    pub created_at: i64,
    /// Effective Plan from the local copy of billing's
    /// `entitlements.changed` (Free until the first one arrives).
    pub plan: PlanId,
    /// Unix seconds; set while a trial runs.
    pub trial_ends_at: Option<i64>,
}

/// Local copy of one Workspace's Plan (billing owns the truth).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanCopy {
    pub workspace_id: String,
    pub plan: PlanId,
    pub trial_ends_at: Option<i64>,
    /// Unix seconds; only a newer copy replaces a stored one.
    pub changed_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserSummary {
    pub id: String,
    pub email: String,
    pub language: Option<String>,
    pub workspace_id: String,
    pub created_at: i64,
}

/// A user's place in a Workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Membership {
    pub workspace_id: String,
    pub user_id: String,
    pub email: Option<String>,
    pub role: String,
    pub joined_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceDetail {
    pub workspace: WorkspaceSummary,
    pub members: Vec<Membership>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserDetail {
    pub user: UserSummary,
    pub memberships: Vec<Membership>,
}

/// One page of a list. `next` continues it; `None` = last page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

impl<T> Page<T> {
    pub fn empty() -> Self {
        Page {
            items: vec![],
            next: None,
        }
    }
}

/// Paging input, already validated (`limit` in `1..=MAX_LIMIT`).
#[derive(Debug, Clone, PartialEq)]
pub struct PageRequest {
    pub limit: usize,
    pub cursor: Option<String>,
}

pub const DEFAULT_LIMIT: usize = 25;
pub const MAX_LIMIT: usize = 100;

impl PageRequest {
    /// `None` when `limit` is out of range.
    pub fn new(limit: Option<usize>, cursor: Option<String>) -> Option<Self> {
        let limit = limit.unwrap_or(DEFAULT_LIMIT);
        (1..=MAX_LIMIT).contains(&limit).then(|| PageRequest {
            limit,
            cursor: cursor.filter(|c| !c.is_empty()),
        })
    }
}
