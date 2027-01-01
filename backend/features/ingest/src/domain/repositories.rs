use async_trait::async_trait;
use shared_entities::observation::Observation;
use shared_entities::regional_band::BandCountries;

use crate::domain::entities::connection::{
    AppSecret, ConnectionView, DataMode, DiscoveredWaba, PhoneNumber, SystemUserToken, Template,
    TokenScope,
};
use crate::domain::entities::connection_health::{HealthScope, Signal, WabaHealth};
use crate::domain::entities::coverage_watermark::{CoverageMarks, DataKind};
use crate::domain::entities::meta_app_connection::MetaAppConnection;
use crate::domain::entities::observation_scope::ObservationScope;
use crate::domain::entities::phone_quality::QualityState;
use crate::domain::entities::raw_payload::RawPayload;
use crate::domain::entities::tech_provider::{ProductApp, SignupCode};
use shared_entities::phone_quality::PhoneQualityChanged;

#[derive(Debug, thiserror::Error)]
#[error("repository error: {0}")]
pub struct RepositoryError(pub String);

/// A Tech Provider connection that receives a WABA's app webhooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedConnection {
    pub connection_id: String,
    pub workspace_id: String,
}

/// Direct lookup of Meta App Connections by id (webhook routing).
#[async_trait]
pub trait ConnectionRepository: Send + Sync {
    async fn find(&self, connection_id: &str)
    -> Result<Option<MetaAppConnection>, RepositoryError>;

    /// The Tech Provider connection holding the WABA (its claim), if any.
    async fn tech_provider_route(
        &self,
        waba_id: &str,
    ) -> Result<Option<RoutedConnection>, RepositoryError>;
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

/// The caller's place in a Workspace (read from the `workspace` feature).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    pub workspace_id: String,
    /// Owners manage Meta App Connections.
    pub can_manage: bool,
}

/// Feature flags (catalog `shared_entities::flag_catalog`), effective for a
/// Workspace. Never fails: a read error gives the flag's safe fallback.
#[async_trait]
pub trait FeatureFlags: Send + Sync {
    async fn enabled(&self, name: &str, workspace_id: &str) -> bool;
}

#[async_trait]
pub trait Memberships: Send + Sync {
    /// The user's Workspace; `None` before the Profile was provisioned.
    async fn of_user(&self, user_id: &str) -> Result<Option<Membership>, RepositoryError>;
}

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    /// Meta rejects the token (invalid, expired, revoked).
    #[error("token rejected by Meta")]
    InvalidToken,
    /// The WABA does not exist or the token may not read it.
    #[error("no access to the WABA")]
    NoAccess,
    #[error("rate limited by Meta")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("Meta unavailable: {0}")]
    Unavailable(String),
    /// Embedded Signup code unknown, used, expired or of another app.
    #[error("signup code invalid")]
    InvalidCode,
}

/// Read-only Graph API calls with the user's token (Polling Data Mode).
#[async_trait]
pub trait MetaGraph: Send + Sync {
    async fn inspect_token(&self, token: &SystemUserToken) -> Result<TokenScope, GraphError>;

    /// The WABA with all its Phone Numbers and Templates.
    async fn discover_waba(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<DiscoveredWaba, GraphError>;

    /// Every Template of the WABA (all pages), with content.
    async fn templates(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<Vec<Template>, GraphError>;

    /// Every Phone Number of the WABA with its Quality Rating (all pages).
    async fn phone_numbers(
        &self,
        token: &SystemUserToken,
        waba_id: &str,
    ) -> Result<Vec<PhoneNumber>, GraphError>;

    /// The token can read this WABA (one cheap call).
    async fn check_waba(&self, token: &SystemUserToken, waba_id: &str) -> Result<(), GraphError>;

    /// The App Secret belongs to the App ID (`InvalidToken` when not).
    async fn check_app_secret(&self, app_id: &str, secret: &AppSecret) -> Result<(), GraphError>;

    /// Subscribes the app that owns the token to the WABA's webhooks
    /// (`NoAccess` when Meta refuses the permission).
    async fn subscribe_app(&self, token: &SystemUserToken, waba_id: &str)
    -> Result<(), GraphError>;

    /// Embedded Signup: the business token for the signup's code, issued to
    /// the product's app (`InvalidCode`; `InvalidToken` = wrong App Secret).
    async fn exchange_code(
        &self,
        app: &ProductApp,
        code: &SignupCode,
    ) -> Result<SystemUserToken, GraphError>;
}

/// Connection health signals (last event, last poll, last error,
/// subscription). Callers treat a failure as best effort: it never fails
/// the webhook or request that produced the signal.
#[async_trait]
pub trait HealthRecorder: Send + Sync {
    async fn record(
        &self,
        connection_id: &str,
        scope: &HealthScope,
        signal: Signal,
    ) -> Result<(), RepositoryError>;
}

/// Read side of connection health (the pollers' skip rules).
#[async_trait]
pub trait HealthReader: Send + Sync {
    /// The WABA's signals (connection-wide issues merged in).
    async fn waba_health(
        &self,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<WabaHealth, RepositoryError>;
}

/// Coverage Watermark marks per (WABA, data kind). Each writer has its own
/// mark (push, poll), so they never overwrite each other. Callers treat
/// write failures as best effort (a missing mark only means one more poll).
#[async_trait]
pub trait CoverageWatermarks: Send + Sync {
    async fn marks(&self, waba_id: &str, kind: DataKind) -> Result<CoverageMarks, RepositoryError>;
    /// Meta pushed `kind` for the WABA (event time `event_at`).
    async fn pushed(
        &self,
        waba_id: &str,
        kind: DataKind,
        source: DataMode,
        event_at: i64,
        received_at: i64,
    ) -> Result<(), RepositoryError>;
    /// A poll read `kind` of the WABA at `at`.
    async fn polled(&self, waba_id: &str, kind: DataKind, at: i64) -> Result<(), RepositoryError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ClaimError {
    /// A WABA was claimed by another connection first (race).
    #[error("WABA already connected")]
    WabaTaken,
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

/// Meta App Connections of a Workspace and the global WABA claims (a WABA
/// belongs to at most one Workspace).
#[async_trait]
pub trait ConnectionAdmin: Send + Sync {
    /// Workspace id holding the WABA, if any.
    async fn waba_owner(&self, waba_id: &str) -> Result<Option<String>, RepositoryError>;

    /// Stores a Polling connection: the token sealed, every WABA claimed
    /// atomically (all or nothing), Phone Numbers and Templates.
    async fn create_polling(
        &self,
        workspace_id: &str,
        token: &SystemUserToken,
        wabas: &[DiscoveredWaba],
        now: i64,
    ) -> Result<ConnectionView, ClaimError>;

    /// Stores a Tech Provider connection (Embedded Signup): the business
    /// token sealed, the product's App ID, the WABAs claimed atomically.
    async fn create_tech_provider(
        &self,
        workspace_id: &str,
        app_id: &str,
        token: &SystemUserToken,
        wabas: &[DiscoveredWaba],
        now: i64,
    ) -> Result<ConnectionView, ClaimError>;

    async fn list(&self, workspace_id: &str) -> Result<Vec<ConnectionView>, RepositoryError>;

    /// The connection if it belongs to the Workspace.
    async fn find_in_workspace(
        &self,
        workspace_id: &str,
        connection_id: &str,
    ) -> Result<Option<ConnectionView>, RepositoryError>;

    /// Replaces the stored token (sealed) of the Workspace's connection.
    async fn replace_token(
        &self,
        workspace_id: &str,
        connection_id: &str,
        token: &SystemUserToken,
        now: i64,
    ) -> Result<(), RepositoryError>;

    /// The stored system user token of the Workspace's connection (opened).
    async fn token(
        &self,
        workspace_id: &str,
        connection_id: &str,
    ) -> Result<Option<SystemUserToken>, RepositoryError>;

    /// Switches the connection to Webhook mode (or re-keys it): stores the
    /// App ID, the App Secret sealed and a fresh verify token hashed.
    /// Returns the plain verify token (shown once).
    async fn enable_webhook(
        &self,
        workspace_id: &str,
        connection_id: &str,
        app_id: &str,
        secret: &AppSecret,
        now: i64,
    ) -> Result<String, RepositoryError>;

    /// A fresh verify token for a Webhook mode connection (shown once).
    async fn rotate_verify_token(
        &self,
        workspace_id: &str,
        connection_id: &str,
        now: i64,
    ) -> Result<String, RepositoryError>;

    /// Back to Polling: drops the App Secret and the verify token, so
    /// webhooks to the connection URL are refused from now on, and advances
    /// the `pricing_analytics` poll watermark of every WABA to
    /// floor_half_hour(`now`) so the spend poller does not re-price the day.
    async fn disable_webhook(
        &self,
        workspace_id: &str,
        connection_id: &str,
        now: i64,
    ) -> Result<(), RepositoryError>;

    /// Deletes the connection, its WABA claims and discovered assets.
    async fn remove(&self, workspace_id: &str, connection_id: &str) -> Result<(), RepositoryError>;
}

/// Tells `workspace` a default Workspace Currency (event bus).
#[async_trait]
pub trait CurrencySuggestions: Send + Sync {
    async fn suggest(
        &self,
        workspace_id: &str,
        connection_id: &str,
        currency: &str,
        now: i64,
    ) -> Result<(), PublishError>;
}

/// Tells `billing` the countries of a Workspace's monitored Phone Numbers
/// (event bus, `regional_band.countries`).
#[async_trait]
pub trait BandCountryReports: Send + Sync {
    async fn report(&self, countries: &BandCountries) -> Result<(), PublishError>;
}

/// A connected WABA with the token to read it (Polling). No `Debug`: it
/// holds the token.
pub struct PollTarget {
    pub workspace_id: String,
    pub connection_id: String,
    pub waba_id: String,
    /// The connection's Data Mode (push modes may skip routine polls).
    pub data_mode: DataMode,
    pub token: SystemUserToken,
}

/// Every connected WABA with a usable token, page by page (a declared
/// index: no scans). WABAs whose token cannot be read are left out.
#[async_trait]
pub trait PollTargets: Send + Sync {
    /// One page and the cursor of the next one.
    async fn page(
        &self,
        cursor: Option<String>,
    ) -> Result<(Vec<PollTarget>, Option<String>), RepositoryError>;

    /// One WABA of one connection (get by key), if connected with a
    /// usable token.
    async fn find(
        &self,
        connection_id: &str,
        waba_id: &str,
    ) -> Result<Option<PollTarget>, RepositoryError>;
}

/// Opaque version of a stored item (optimistic concurrency); only the
/// repository that made it can read it.
#[derive(Clone)]
pub struct RowVersion(pub std::sync::Arc<dyn std::any::Any + Send + Sync>);

impl std::fmt::Debug for RowVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RowVersion(..)")
    }
}

/// The stored Quality Rating state of one Phone Number. `version: None`:
/// no row yet (a number Meta added after connect).
#[derive(Debug, Clone, Default)]
pub struct StoredQuality {
    pub state: QualityState,
    pub version: Option<RowVersion>,
}

/// Quality Rating state per Phone Number (on the Phone Number row, under
/// its WABA). Writes are conditional on the version read: first writer
/// wins between a poll and a push refresh.
#[async_trait]
pub trait PhoneQualityStore: Send + Sync {
    async fn load(
        &self,
        waba_id: &str,
        phone_number_id: &str,
    ) -> Result<StoredQuality, RepositoryError>;

    /// Stores the reading (names, raw rating, `checked_at`) and `next` if
    /// given (a change: `changed_at`), if the row is still at `expected`.
    /// `Ok(false)`: another writer won; re-read.
    async fn save(
        &self,
        waba_id: &str,
        reading: &PhoneNumber,
        next: Option<&QualityState>,
        at: i64,
        expected: &StoredQuality,
    ) -> Result<bool, RepositoryError>;
}

/// Hands Quality Rating changes to `alerts` (event bus,
/// `phone_quality.changed`, envelope id = the signal's event id).
#[async_trait]
pub trait QualitySignals: Send + Sync {
    async fn publish(&self, signal: &PhoneQualityChanged) -> Result<(), PublishError>;
}
