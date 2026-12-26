//! Changes to Workspace settings and to the user's UI language. Input is
//! validated as a whole: one bad field rejects the update.

use crate::domain::entities::account::{Account, Language};
use crate::domain::entities::workspace::{Currency, CurrencySource, Timezone};
use crate::domain::repositories::{AccountRepository, StorageError};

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
    mut account: Account,
    change: SettingsChange,
    accounts: &dyn AccountRepository,
) -> Result<Account, UpdateError> {
    if !account.member.role.can_manage_workspace() {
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

    let settings = &mut account.workspace.settings;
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
    accounts
        .save_settings(&account.workspace.id, &account.workspace.settings)
        .await?;
    Ok(account)
}

pub async fn update_language(
    mut account: Account,
    language: &str,
    accounts: &dyn AccountRepository,
) -> Result<Account, UpdateError> {
    let language = Language::from_tag(language).ok_or(UpdateError::InvalidLanguage)?;
    accounts
        .save_language(&account.profile.user_id, language)
        .await?;
    account.profile.language = Some(language);
    Ok(account)
}
