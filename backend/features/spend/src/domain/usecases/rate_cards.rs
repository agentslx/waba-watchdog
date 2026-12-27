//! Rate Card versions: seed the repo CSVs at deploy, operator uploads,
//! history, and loading every version for the pricing engine.

use crate::domain::entities::rate_card::{
    CsvError, EffectiveDate, Operator, RateCard, RateCardBook, RateCardSource, VersionStatus,
    parse_rate_card_csv,
};
use crate::domain::repositories::{RateCardRepository, RepoError};

/// Longest upload reason (characters).
pub const MAX_REASON_CHARS: usize = 500;

/// A Rate Card CSV shipped in the repo (`rate_cards/<date>.csv`).
#[derive(Debug, Clone, Copy)]
pub struct BuiltinRateCard {
    pub effective_from: &'static str,
    pub csv: &'static str,
}

/// Every stored version, ready for [`price_message`](super::price_message::price_message).
pub async fn load_book(repo: &dyn RateCardRepository) -> Result<RateCardBook, RepoError> {
    Ok(RateCardBook::new(repo.all().await?))
}

/// Every version, newest date first, with its status at `now`.
pub async fn rate_card_history(
    repo: &dyn RateCardRepository,
    now: i64,
) -> Result<Vec<(RateCard, VersionStatus)>, RepoError> {
    let book = load_book(repo).await?;
    Ok(book
        .history(now)
        .into_iter()
        .map(|(c, s)| (c.clone(), s))
        .collect())
}

/// One version with its status at `now`.
pub async fn rate_card_detail(
    repo: &dyn RateCardRepository,
    id: &str,
    now: i64,
) -> Result<Option<(RateCard, VersionStatus)>, RepoError> {
    Ok(rate_card_history(repo, now)
        .await?
        .into_iter()
        .find(|(c, _)| c.id == id))
}

#[derive(Debug, thiserror::Error)]
pub enum SeedError {
    #[error("repo rate card {0}: bad effective date")]
    Date(&'static str),
    #[error("repo rate card {0}: {1}")]
    Csv(&'static str, CsvError),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

/// Stores each repo version not stored yet (idempotent: every cold start
/// after a deploy calls it). Returns how many were added. A repo version
/// never replaces an upload: for the same date, uploads win when pricing.
pub async fn seed_rate_cards(
    repo: &dyn RateCardRepository,
    builtins: &[BuiltinRateCard],
    now: i64,
) -> Result<usize, SeedError> {
    let mut added = 0;
    for b in builtins {
        let effective_from =
            EffectiveDate::parse(b.effective_from).ok_or(SeedError::Date(b.effective_from))?;
        let markets =
            parse_rate_card_csv(b.csv).map_err(|e| SeedError::Csv(b.effective_from, e))?;
        let card = RateCard {
            id: format!("{}.repo", effective_from.as_str()),
            effective_from,
            source: RateCardSource::Repo,
            uploaded_at: now,
            uploaded_by: None,
            reason: None,
            markets,
        };
        match repo.add(&card).await {
            Ok(()) => added += 1,
            Err(RepoError::Exists) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(added)
}

/// An operator's new version.
#[derive(Debug, Clone)]
pub struct UploadRateCard<'a> {
    pub effective_from: &'a str,
    pub csv: &'a str,
    pub reason: Option<String>,
    pub operator: Operator,
}

#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    #[error("invalid effective date")]
    EffectiveDate,
    #[error(transparent)]
    Csv(CsvError),
    #[error("reason too long")]
    ReasonTooLong,
    #[error(transparent)]
    Repo(#[from] RepoError),
}

/// Validates and stores a new version (audited). Any date is accepted:
/// past dates correct history (same date: the upload wins), future dates
/// schedule a change.
pub async fn upload_rate_card(
    repo: &dyn RateCardRepository,
    input: UploadRateCard<'_>,
    now: i64,
) -> Result<(RateCard, VersionStatus), UploadError> {
    let effective_from =
        EffectiveDate::parse(input.effective_from.trim()).ok_or(UploadError::EffectiveDate)?;
    let reason = input
        .reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    if reason
        .as_ref()
        .is_some_and(|r| r.chars().count() > MAX_REASON_CHARS)
    {
        return Err(UploadError::ReasonTooLong);
    }
    let markets = parse_rate_card_csv(input.csv).map_err(UploadError::Csv)?;
    let card = RateCard {
        id: format!("{}.{now}", effective_from.as_str()),
        effective_from,
        source: RateCardSource::Upload,
        uploaded_at: now,
        uploaded_by: Some(input.operator),
        reason,
        markets,
    };
    repo.add(&card).await?;
    let status = rate_card_history(repo, now)
        .await?
        .into_iter()
        .find(|(c, _)| c.id == card.id)
        .map(|(_, s)| s)
        .unwrap_or(VersionStatus::Past);
    Ok((card, status))
}
