//! Wire types of the `workspace` API. Error bodies are `{"code": "<stable>"}`;
//! the app translates the code.

use serde::{Deserialize, Serialize};

use crate::domain::entities::account::Account;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspacePatch {
    pub timezone: Option<String>,
    pub currency: Option<String>,
    pub onboarding_completed: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MePatch {
    pub language: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmailCheck {
    pub email: String,
}

#[derive(Debug, Serialize)]
pub struct EmailAllowed {
    pub allowed: bool,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
}

/// `GET /workspace` and every successful PATCH.
#[derive(Debug, Serialize)]
pub struct AccountResponse {
    pub user: UserOut,
    pub member: MemberOut,
    pub workspace: WorkspaceOut,
}

#[derive(Debug, Serialize)]
pub struct UserOut {
    pub id: String,
    pub email: String,
    /// One of the 6 app locales, or null until chosen.
    pub language: Option<&'static str>,
    pub is_admin: bool,
}

#[derive(Debug, Serialize)]
pub struct MemberOut {
    pub role: &'static str,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceOut {
    pub id: String,
    pub timezone: String,
    pub currency: String,
    pub onboarding_completed: bool,
    pub created_at: i64,
}

impl AccountResponse {
    pub fn new(account: &Account, is_admin: bool) -> Self {
        let settings = &account.workspace.settings;
        AccountResponse {
            user: UserOut {
                id: account.profile.user_id.as_str().to_owned(),
                email: account.profile.email.clone(),
                language: account.profile.language.map(|l| l.tag()),
                is_admin,
            },
            member: MemberOut {
                role: account.member.role.as_str(),
            },
            workspace: WorkspaceOut {
                id: account.workspace.id.as_str().to_owned(),
                timezone: settings.timezone.as_str().to_owned(),
                currency: settings.currency.as_str().to_owned(),
                onboarding_completed: settings.onboarding_completed,
                created_at: account.workspace.created_at,
            },
        }
    }
}
