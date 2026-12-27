//! Tables of `ingest` (infra-db). Rows are `pub` so Seam-1 tests can read
//! stored state through the tables API.

use infra_cipher::Sealed;
use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

/// Connections of one Workspace (for the future `workspace` feature).
pub const CONNECTIONS_BY_WORKSPACE: Index = Index::new("by_workspace");

/// One Meta App Connection. Key: `connection_id` alone (direct lookup on
/// every webhook). Secrets are sealed with AAD
/// `[workspace_id, connection_id, <field name>]`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAppConnectionRow {
    pub connection_id: String,
    pub workspace_id: String,
    pub app_id: String,
    pub app_secret: Sealed,
    pub system_user_token: Option<Sealed>,
    /// Hex SHA-256 of the verify token; the plain token is shown once.
    pub verify_token_sha256: String,
    /// Unix seconds.
    pub created_at: i64,
}

/// Key of one Meta App Connection (also for tests reading it back).
pub fn connection_key(connection_id: &str) -> Key {
    Key::single(connection_id)
}

impl Entity for MetaAppConnectionRow {
    const TABLE: &'static str = "meta_app_connection";
    const INDEXES: &'static [Index] = &[CONNECTIONS_BY_WORKSPACE];

    fn key(&self) -> Key {
        connection_key(&self.connection_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == CONNECTIONS_BY_WORKSPACE)
            .then(|| Key::new(&self.workspace_id, &self.connection_id))
    }
}

/// Whole-payload dedupe key: one per (connection, sha256(body)), 7 days.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookDedupeRow {
    pub connection_id: String,
    pub sha256: String,
    pub received_at: i64,
    pub expires_at: i64,
}

impl Entity for WebhookDedupeRow {
    const TABLE: &'static str = "webhook_dedupe";

    fn key(&self) -> Key {
        Key::new(&self.connection_id, &self.sha256)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// Accepted payload (sanitized), 30 days; `sha256` is of the signed bytes
/// (dedupe). Sorted by arrival under the connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookPayloadRow {
    pub connection_id: String,
    pub workspace_id: String,
    pub sha256: String,
    /// Sanitized body (metadata only, no message content or end-user phone
    /// numbers), re-serialized JSON. Not the signed bytes.
    pub body: String,
    pub received_at: i64,
    pub expires_at: i64,
}

impl WebhookPayloadRow {
    /// Sort key: zero-padded arrival time, then hash (unique per connection).
    pub fn sort_key(received_at: i64, sha256: &str) -> String {
        format!("{received_at:012}#{sha256}")
    }
}

impl Entity for WebhookPayloadRow {
    const TABLE: &'static str = "webhook_payload";

    fn key(&self) -> Key {
        Key::new(
            &self.connection_id,
            Self::sort_key(self.received_at, &self.sha256),
        )
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// Observation natural key, one per (Workspace, key), 7 days. Written only
/// after the Observation was published (publish-then-mark, at-least-once).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationDedupeRow {
    pub workspace_id: String,
    pub natural_key: String,
    pub event_type: String,
    pub connection_id: String,
    /// Unix seconds: when the fact happened / when we got it.
    pub occurred_at: i64,
    pub received_at: i64,
    pub expires_at: i64,
}

impl Entity for ObservationDedupeRow {
    const TABLE: &'static str = "observation_dedupe";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.natural_key)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}
