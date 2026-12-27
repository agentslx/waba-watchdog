//! Profile: what a signed-in user sees of themselves (`GET /workspace`):
//! their stored user record, their Member record and the Workspace it belongs to.

use shared_entities::UserId;

use super::member::Member;
use super::workspace::{Workspace, WorkspaceId};

/// UI language: one of the 6 launch locales of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Es419,
    PtBr,
    Id,
    ZhCn,
    Vi,
}

impl Language {
    pub const ALL: [Language; 6] = [
        Language::En,
        Language::Es419,
        Language::PtBr,
        Language::Id,
        Language::ZhCn,
        Language::Vi,
    ];

    /// BCP 47 tag, same spelling as the app locales.
    pub fn tag(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Es419 => "es-419",
            Language::PtBr => "pt-BR",
            Language::Id => "id",
            Language::ZhCn => "zh-CN",
            Language::Vi => "vi",
        }
    }

    /// Exact tag only (`pt-BR`, not `pt` or `pt-br`).
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.tag() == tag)
    }
}

/// Stored per-user record of this feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserProfile {
    pub user_id: UserId,
    pub email: String,
    /// `None` until the user picks one (the app then uses the URL locale).
    pub language: Option<Language>,
    /// The Workspace provisioned at first login.
    pub workspace_id: WorkspaceId,
    /// Unix seconds.
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub user: UserProfile,
    pub member: Member,
    pub workspace: Workspace,
}
