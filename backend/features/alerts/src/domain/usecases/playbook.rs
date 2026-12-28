//! Playbooks with operator texts: the Playbook of an Alert (built-in steps
//! and links + the texts of the version it was created with), saving a new
//! version (operator, audited, optimistic), and the editor preview.

use crate::domain::entities::alert::Alert;
use crate::domain::entities::message::RenderedAlert;
use crate::domain::entities::playbook::{Playbook, PlaybookVariant, playbook_for, variant_for};
use crate::domain::entities::playbook_content::{
    ContentError, Operator, PlaybookContent, PlaybookVersion, normalize, sample_alert,
};
use crate::domain::repositories::{AlertRenderer, PlaybookRepository, StoreError};
use crate::domain::usecases::thresholds::{SetError, check_reason};

/// History entries shown in the editor.
pub const HISTORY_LIMIT: usize = 50;

/// The Playbook of an Alert: built-in, plus the operator texts of the
/// version current when it opened. A missing version (never expected)
/// falls back to built-in.
pub async fn playbook_of(
    repo: &dyn PlaybookRepository,
    alert: &Alert,
) -> Result<Playbook, StoreError> {
    let mut playbook = playbook_for(alert);
    if let Some(v) = alert.playbook_version {
        match repo.version(playbook.variant, v).await? {
            Some(version) if !version.content.is_empty() => playbook.custom = Some(version.content),
            Some(_) => {}
            None => tracing::warn!(
                variant = playbook.variant.key(),
                version = v,
                "Playbook version missing; built-in texts used"
            ),
        }
    }
    Ok(playbook)
}

/// Version of the variant's texts a new Alert keeps (`None`: never edited).
pub async fn version_for_new(
    repo: &dyn PlaybookRepository,
    alert: &Alert,
) -> Result<Option<u32>, StoreError> {
    Ok(repo.current(variant_for(alert)).await?.map(|v| v.version))
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error(transparent)]
    Content(#[from] ContentError),
    #[error(transparent)]
    Reason(SetError),
    /// `base_version` is not the current version.
    #[error("changed meanwhile")]
    Conflict,
    #[error(transparent)]
    Store(StoreError),
}

impl From<StoreError> for SaveError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Conflict => SaveError::Conflict,
            e => SaveError::Store(e),
        }
    }
}

/// Saves the operator's texts of `variant` as a new version. `base_version`
/// = the version the editor started from (`None`: never edited); another
/// one is a `Conflict`. Empty content = back to built-in (still a version).
pub async fn save_playbook(
    repo: &dyn PlaybookRepository,
    variant: PlaybookVariant,
    content: PlaybookContent,
    base_version: Option<u32>,
    operator: &Operator,
    reason: Option<&str>,
    now: i64,
) -> Result<PlaybookVersion, SaveError> {
    let content = normalize(variant, content)?;
    let reason = check_reason(reason).map_err(SaveError::Reason)?;
    let previous = repo.current(variant).await?;
    if previous.as_ref().map(|p| p.version) != base_version {
        return Err(SaveError::Conflict);
    }
    let next = PlaybookVersion {
        variant: variant.key().to_owned(),
        version: previous.as_ref().map_or(1, |p| p.version + 1),
        content,
        at: now,
        by: operator.clone(),
        reason: Some(reason),
    };
    repo.save(previous.as_ref(), &next).await?;
    Ok(next)
}

/// The variant rendered for a sample Alert with `content` (not saved).
pub fn preview(
    renderer: &dyn AlertRenderer,
    variant: PlaybookVariant,
    content: PlaybookContent,
    locale: &str,
    now: i64,
) -> Result<RenderedAlert, ContentError> {
    let content = normalize(variant, content)?;
    let alert = sample_alert(variant, now);
    let mut playbook = playbook_for(&alert);
    playbook.custom = (!content.is_empty()).then_some(content);
    Ok(renderer.render(&alert, &playbook, locale, "UTC"))
}
