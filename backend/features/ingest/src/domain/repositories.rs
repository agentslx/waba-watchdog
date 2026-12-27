use async_trait::async_trait;
use shared_entities::observation::Observation;

use crate::domain::entities::meta_app_connection::MetaAppConnection;
use crate::domain::entities::observation_scope::ObservationScope;
use crate::domain::entities::raw_payload::RawPayload;

#[derive(Debug, thiserror::Error)]
#[error("repository error: {0}")]
pub struct RepositoryError(pub String);

/// Direct lookup of Meta App Connections by id (webhook routing).
#[async_trait]
pub trait ConnectionRepository: Send + Sync {
    async fn find(&self, connection_id: &str)
    -> Result<Option<MetaAppConnection>, RepositoryError>;
}

/// Accepted raw webhook payloads. The dedupe marker is written only after
/// every Observation of the payload was published (publish-then-mark): a
/// crash in between makes Meta's retry run again instead of being dropped.
#[async_trait]
pub trait PayloadRepository: Send + Sync {
    /// The same body (`sha256`) was already fully processed for this
    /// connection.
    async fn is_processed(
        &self,
        connection_id: &str,
        sha256: &str,
    ) -> Result<bool, RepositoryError>;

    /// Stores the payload and its dedupe marker (atomic). Idempotent: a
    /// concurrent delivery that finished first is not an error.
    async fn mark_processed(&self, payload: RawPayload) -> Result<(), RepositoryError>;
}

/// Natural-key dedupe of Observations (7 days), marked only after publish.
#[async_trait]
pub trait ObservationRepository: Send + Sync {
    /// The Observation's natural key was already published in its Workspace.
    async fn is_published(
        &self,
        scope: &ObservationScope,
        observation: &Observation,
    ) -> Result<bool, RepositoryError>;

    /// Records the natural key after a successful publish. Idempotent.
    async fn mark_published(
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
