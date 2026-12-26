use async_trait::async_trait;
use shared_entities::observation::Observation;

use crate::domain::entities::meta_app_connection::MetaAppConnection;
use crate::domain::entities::observation_scope::{ObservationScope, RecordOutcome};
use crate::domain::entities::raw_payload::{RawPayload, StoreOutcome};

#[derive(Debug, thiserror::Error)]
#[error("repository error: {0}")]
pub struct RepositoryError(pub String);

/// Direct lookup of Meta App Connections by id (webhook routing).
#[async_trait]
pub trait ConnectionRepository: Send + Sync {
    async fn find(&self, connection_id: &str)
    -> Result<Option<MetaAppConnection>, RepositoryError>;
}

/// Accepted raw webhook payloads.
#[async_trait]
pub trait PayloadRepository: Send + Sync {
    /// Stores the payload unless the same body (`sha256`) was already stored
    /// for this connection. Atomic: dedupe key and payload or nothing.
    async fn store_once(&self, payload: RawPayload) -> Result<StoreOutcome, RepositoryError>;

    /// Drops the dedupe key of a stored payload so a retry of the same body
    /// is processed again (used when processing failed after storing).
    async fn release(&self, connection_id: &str, sha256: &str) -> Result<(), RepositoryError>;
}

/// Natural-key dedupe of Observations (first writer wins, 7 days).
#[async_trait]
pub trait ObservationRepository: Send + Sync {
    /// Records the Observation's natural key in its Workspace unless
    /// already there.
    async fn record_once(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<RecordOutcome, RepositoryError>;

    /// Removes a recorded key (publish failed: let a retry publish it).
    async fn forget(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<(), RepositoryError>;
}

#[derive(Debug, thiserror::Error)]
#[error("publish error: {0}")]
pub struct PublishError(pub String);

/// Hands new Observations to other domains (event bus).
#[async_trait]
pub trait ObservationPublisher: Send + Sync {
    async fn publish(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<(), PublishError>;
}
