//! Ports the use cases need; impls in `data`.

use async_trait::async_trait;

use crate::domain::entities::rate_card::RateCard;

#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    /// A version with this id is already stored.
    #[error("rate card version exists")]
    Exists,
    #[error("storage: {0}")]
    Storage(String),
}

/// Every Rate Card version (a few dozen at most, one small item each).
#[async_trait]
pub trait RateCardRepository: Send + Sync {
    async fn all(&self) -> Result<Vec<RateCard>, RepoError>;

    /// Stores a new version (never overwrites: `Exists`). An upload (with
    /// `uploaded_by`) is written together with its audit entry.
    async fn add(&self, card: &RateCard) -> Result<(), RepoError>;
}
