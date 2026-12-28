//! Tables of `ingest` (infra-db). Rows are `pub` so Seam-1 tests can read
//! stored state through the tables API.

use infra_cipher::Sealed;
use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

/// Connections of one Workspace (`GET /connections`).
pub const CONNECTIONS_BY_WORKSPACE: Index = Index::new("by_workspace");

fn webhook_mode() -> String {
    "webhook".to_owned()
}

/// One Meta App Connection. Key: `connection_id` alone (direct lookup on
/// every webhook). Secrets are sealed with AAD
/// `[workspace_id, connection_id, <field name>]`. Webhook mode has the App
/// Secret and verify token; Polling mode only the system user token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAppConnectionRow {
    pub connection_id: String,
    pub workspace_id: String,
    /// `polling`, `webhook`, `tech_provider` (rows before ticket 20: webhook).
    #[serde(default = "webhook_mode")]
    pub data_mode: String,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub app_secret: Option<Sealed>,
    pub system_user_token: Option<Sealed>,
    /// Last 4 characters of the system user token (shown to the user).
    #[serde(default)]
    pub token_hint: Option<String>,
    /// Hex SHA-256 of the verify token; the plain token is shown once.
    #[serde(default)]
    pub verify_token_sha256: Option<String>,
    /// Unix seconds.
    pub created_at: i64,
    #[serde(default)]
    pub token_updated_at: Option<i64>,
    /// Last Webhook mode setup (App Secret or verify token change).
    #[serde(default)]
    pub webhook_configured_at: Option<i64>,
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

/// Global WABA claim: a WABA belongs to at most one Workspace. Written
/// with put-if-absent in the same transaction as its connection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WabaClaimRow {
    pub waba_id: String,
    pub workspace_id: String,
    pub connection_id: String,
    pub claimed_at: i64,
}

impl WabaClaimRow {
    pub fn key_of(waba_id: &str) -> Key {
        Key::single(waba_id)
    }
}

impl Entity for WabaClaimRow {
    const TABLE: &'static str = "waba_claim";

    fn key(&self) -> Key {
        Self::key_of(&self.waba_id)
    }
}

/// Every connected WABA, for the pollers (one partition, sorted by WABA id:
/// a daily job reads it page by page).
pub const ALL_WABAS: Index = Index::new("all_wabas");
/// The one partition of [`ALL_WABAS`].
pub const ALL_WABAS_PARTITION: &str = "all";

/// A WABA under its connection (discovered with the connection's token).
/// Templates are not kept here: `templates` owns Template state (from the
/// `observation.template_state` Observations ingest publishes).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedWabaRow {
    pub connection_id: String,
    pub waba_id: String,
    pub workspace_id: String,
    pub name: Option<String>,
    /// Meta's currency of the WABA (ISO 4217).
    pub currency: Option<String>,
    pub timezone_id: Option<String>,
    pub template_count: u32,
    pub discovered_at: i64,
}

impl Entity for ConnectedWabaRow {
    const TABLE: &'static str = "connected_waba";
    const INDEXES: &'static [Index] = &[ALL_WABAS];

    fn key(&self) -> Key {
        Key::new(&self.connection_id, &self.waba_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == ALL_WABAS).then(|| Key::new(ALL_WABAS_PARTITION, &self.waba_id))
    }
}

/// Scope value of connection-wide health signals.
pub const HEALTH_SCOPE_CONNECTION: &str = "connection";

/// One health signal of a connection: the latest of its kind (`event`,
/// `poll`, `issue`, `subscription`) per scope (a WABA id, or
/// [`HEALTH_SCOPE_CONNECTION`]). Each writer owns its kind, so writers
/// never race on one row. Kept until the connection is removed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionHealthRow {
    pub connection_id: String,
    pub scope: String,
    pub kind: String,
    /// Unix seconds.
    pub at: i64,
    /// Issue code or subscription status.
    #[serde(default)]
    pub code: Option<String>,
}

impl Entity for ConnectionHealthRow {
    const TABLE: &'static str = "connection_health";

    fn key(&self) -> Key {
        Key::new(&self.connection_id, format!("{}#{}", self.scope, self.kind))
    }
}

/// A Phone Number under its WABA, with its Quality Rating state (ticket
/// 27: `ingest` owns it; written by connect, the hourly quality poll and
/// the push refresh, conditional on the version read).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WabaPhoneNumberRow {
    pub waba_id: String,
    pub phone_number_id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    /// Meta's raw value as last read (`UNKNOWN` kept).
    pub quality_rating: Option<String>,
    pub discovered_at: i64,
    /// Last known rating (`GREEN|YELLOW|RED`), kept through `UNKNOWN`.
    #[serde(default)]
    pub quality_known: Option<String>,
    /// 0 = never assessed (only connect wrote the rating); +1 per change.
    #[serde(default)]
    pub quality_revision: u32,
    #[serde(default)]
    pub quality_checked_at: Option<i64>,
    #[serde(default)]
    pub quality_changed_at: Option<i64>,
}

impl Entity for WabaPhoneNumberRow {
    const TABLE: &'static str = "waba_phone_number";

    fn key(&self) -> Key {
        Key::new(&self.waba_id, &self.phone_number_id)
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

/// One writer's Coverage Watermark mark for a (WABA, data kind): `writer`
/// `push` (a webhook delivered that kind) or `poll` (a poll read it). Each
/// writer owns its row, so webhook and poll never overwrite each other.
/// Under the WABA; removed with it. Kept (no TTL).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageMarkRow {
    pub waba_id: String,
    /// `template_category`, ...
    pub kind: String,
    /// `push` or `poll`.
    pub writer: String,
    /// Data Mode that delivered it (`polling` for polls).
    pub source: String,
    /// Arrival (push) or poll time, Unix seconds.
    pub at: i64,
    /// Meta's event time of the last push.
    #[serde(default)]
    pub last_event_at: Option<i64>,
}

impl Entity for CoverageMarkRow {
    const TABLE: &'static str = "coverage_watermark";

    fn key(&self) -> Key {
        Key::new(&self.waba_id, format!("{}#{}", self.kind, self.writer))
    }
}
