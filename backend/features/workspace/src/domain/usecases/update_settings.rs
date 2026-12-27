//! Changes to Workspace settings and to the user's UI language. Input is
//! validated as a whole: one bad field rejects the update.

use crate::domain::entities::profile::{Language, Profile};
use crate::domain::entities::workspace::{Currency, SettingsPatch, Timezone, WorkspaceId};
use crate::domain::repositories::{ProfileRepository, StorageError};

/// Raw fields from the request; `None` = unchanged.
#[derive(Debug, Default)]
pub struct SettingsChange {
    pub timezone: Option<String>,
    pub currency: Option<String>,
    pub onboarding_completed: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("invalid timezone")]
    InvalidTimezone,
    #[error("invalid currency")]
    InvalidCurrency,
    #[error("invalid language")]
    InvalidLanguage,
    #[error("member may not manage the workspace")]
    Forbidden,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub async fn update_workspace_settings(
    mut profile: Profile,
    change: SettingsChange,
    profiles: &dyn ProfileRepository,
) -> Result<Profile, UpdateError> {
    if !profile.member.role.can_manage_workspace() {
        return Err(UpdateError::Forbidden);
    }
    let timezone = change
        .timezone
        .map(|tz| Timezone::parse(&tz).ok_or(UpdateError::InvalidTimezone))
        .transpose()?;
    let currency = change
        .currency
        .map(|c| Currency::parse(&c).ok_or(UpdateError::InvalidCurrency))
        .transpose()?;

    let patch = SettingsPatch {
        timezone,
        currency,
        onboarding_completed: change.onboarding_completed,
        suggested_currency: None,
    };
    profile.workspace.settings = profiles
        .update_settings(&profile.workspace.id, &patch)
        .await?;
    Ok(profile)
}

pub async fn update_language(
    mut profile: Profile,
    language: &str,
    profiles: &dyn ProfileRepository,
) -> Result<Profile, UpdateError> {
    let language = Language::from_tag(language).ok_or(UpdateError::InvalidLanguage)?;
    profiles
        .save_language(&profile.user.user_id, language)
        .await?;
    profile.user.language = Some(language);
    Ok(profile)
}

/// A currency suggested by another domain (`workspace.currency_suggested`):
/// becomes the Workspace Currency only while the initial default is still
/// in place. An unknown code is ignored. Idempotent.
pub async fn apply_suggested_currency(
    workspace_id: &WorkspaceId,
    currency: &str,
    profiles: &dyn ProfileRepository,
) -> Result<(), StorageError> {
    let Some(currency) = Currency::parse(currency) else {
        tracing::warn!("suggested currency is not a known ISO 4217 code, ignored");
        return Ok(());
    };
    let patch = SettingsPatch {
        suggested_currency: Some(currency),
        ..SettingsPatch::default()
    };
    profiles.update_settings(workspace_id, &patch).await?;
    Ok(())
}
