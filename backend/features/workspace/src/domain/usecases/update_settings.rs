//! Changes to Workspace settings and to the user's UI language. Input is
//! validated as a whole: one bad field rejects the update.

use crate::domain::entities::profile::{Language, Profile};
use crate::domain::entities::workspace::{Currency, CurrencySource, Timezone};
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

    let settings = &mut profile.workspace.settings;
    if let Some(tz) = timezone {
        settings.timezone = tz;
    }
    if let Some(c) = currency {
        settings.currency = c;
        settings.currency_source = CurrencySource::User;
    }
    if let Some(done) = change.onboarding_completed {
        settings.onboarding_completed = done;
    }
    profiles
        .save_settings(&profile.workspace.id, &profile.workspace.settings)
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
