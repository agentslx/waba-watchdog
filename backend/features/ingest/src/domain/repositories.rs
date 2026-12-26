use async_trait::async_trait;

use crate::domain::entities::meta_app_connection::MetaAppConnection;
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
}
