//! Wire types of the `admin` API. Error bodies are `{"code": "<stable>"}`.

use serde::{Deserialize, Serialize};

use crate::domain::entities::directory::{
    Membership, Page, UserDetail, UserSummary, WorkspaceDetail, WorkspaceSummary,
};

/// `?q=&limit=&cursor=` of the list routes.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    #[serde(default)]
    pub q: String,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub id: String,
    pub email: String,
}

#[derive(Debug, Serialize)]
pub struct ListResponse<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

impl<A> ListResponse<A> {
    pub fn from_page<D>(page: Page<D>, f: impl Fn(D) -> A) -> Self {
        ListResponse {
            items: page.items.into_iter().map(f).collect(),
            next_cursor: page.next,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct OwnerJson {
    pub id: String,
    pub email: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceJson {
    pub id: String,
    pub owner: OwnerJson,
    /// `pending` | `completed`.
    pub onboarding: &'static str,
    pub timezone: String,
    pub currency: String,
    pub created_at: i64,
    /// Effective Plan id (`free`, `pro`, ...), from billing's
    /// `entitlements.changed`; the detail drawer reads billing directly.
    pub plan: &'static str,
    /// Unix seconds; set while a trial runs.
    pub trial_ends_at: Option<i64>,
}

impl From<WorkspaceSummary> for WorkspaceJson {
    fn from(w: WorkspaceSummary) -> Self {
        WorkspaceJson {
            id: w.id,
            owner: OwnerJson {
                id: w.owner.id,
                email: w.owner.email,
            },
            onboarding: w.onboarding.as_str(),
            timezone: w.timezone,
            currency: w.currency,
            created_at: w.created_at,
            plan: w.plan.as_str(),
            trial_ends_at: w.trial_ends_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct UserJson {
    pub id: String,
    pub email: String,
    pub language: Option<String>,
    pub workspace_id: String,
    pub created_at: i64,
}

impl From<UserSummary> for UserJson {
    fn from(u: UserSummary) -> Self {
        UserJson {
            id: u.id,
            email: u.email,
            language: u.language,
            workspace_id: u.workspace_id,
            created_at: u.created_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MembershipJson {
    pub workspace_id: String,
    pub user_id: String,
    pub email: Option<String>,
    pub role: String,
    pub joined_at: i64,
}

impl From<Membership> for MembershipJson {
    fn from(m: Membership) -> Self {
        MembershipJson {
            workspace_id: m.workspace_id,
            user_id: m.user_id,
            email: m.email,
            role: m.role,
            joined_at: m.joined_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WorkspaceDetailJson {
    pub workspace: WorkspaceJson,
    pub members: Vec<MembershipJson>,
}

impl From<WorkspaceDetail> for WorkspaceDetailJson {
    fn from(d: WorkspaceDetail) -> Self {
        WorkspaceDetailJson {
            workspace: d.workspace.into(),
            members: d.members.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct UserDetailJson {
    pub user: UserJson,
    pub memberships: Vec<MembershipJson>,
}

impl From<UserDetail> for UserDetailJson {
    fn from(d: UserDetail) -> Self {
        UserDetailJson {
            user: d.user.into(),
            memberships: d.memberships.into_iter().map(Into::into).collect(),
        }
    }
}
