//! Ports of the auth domain. Impls live in `data/`.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use shared_entities::User;

use crate::domain::entities::login_code::LoginCode;
use crate::domain::entities::oidc::{AuthorizationRequest, PendingLogin, ProviderIdentity};
use crate::domain::entities::session::{RefreshToken, SessionFamily};
use crate::domain::entities::user::{LoginIdentity, UserRecord};

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

/// Opaque optimistic-concurrency token of a stored item (the data layer
/// puts its own version in here).
#[derive(Clone)]
pub struct Revision(pub Arc<dyn Any + Send + Sync>);

/// A stored value with the [`Revision`] it was read at.
#[derive(Clone)]
pub struct Stored<T> {
    pub value: T,
    pub revision: Revision,
}

pub enum CreateOutcome {
    Created,
    /// The Login Identity already exists (a concurrent first sign-in).
    AlreadyExists,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn by_identity(
        &self,
        method: &str,
        subject: &str,
    ) -> Result<Option<UserRecord>, StorageError>;
    async fn get(&self, user_id: &str) -> Result<Option<UserRecord>, StorageError>;
    /// User and its first Login Identities, all or nothing.
    async fn create(
        &self,
        user: &UserRecord,
        identities: &[LoginIdentity],
    ) -> Result<CreateOutcome, StorageError>;
    /// Adds a Login Identity to an existing user (`AlreadyExists` if the
    /// identity is taken).
    async fn link(&self, identity: &LoginIdentity) -> Result<CreateOutcome, StorageError>;
    async fn save(&self, user: &UserRecord) -> Result<(), StorageError>;
}

#[async_trait]
pub trait CodeRepository: Send + Sync {
    /// Stores the pending code for its email, replacing an older one.
    async fn put(&self, code: &LoginCode) -> Result<(), StorageError>;
    async fn get(&self, email: &str) -> Result<Option<Stored<LoginCode>>, StorageError>;
    /// Writes `code` if nothing changed since `revision`; `false` = lost a race.
    async fn update(&self, code: &LoginCode, revision: &Revision) -> Result<bool, StorageError>;
}

#[async_trait]
pub trait SessionRepository: Send + Sync {
    async fn put_family(&self, family: &SessionFamily) -> Result<(), StorageError>;
    async fn family(
        &self,
        user_id: &str,
        family_id: &str,
    ) -> Result<Option<SessionFamily>, StorageError>;
    /// Every family of the user (also revoked and expired ones not yet gone).
    async fn families(&self, user_id: &str) -> Result<Vec<SessionFamily>, StorageError>;
    async fn put_token(&self, token: &RefreshToken) -> Result<(), StorageError>;
    async fn token(&self, hash: &str) -> Result<Option<Stored<RefreshToken>>, StorageError>;
    /// Writes `token` if nothing changed since `revision`; `false` = lost a race.
    async fn update_token(
        &self,
        token: &RefreshToken,
        revision: &Revision,
    ) -> Result<bool, StorageError>;
}

/// Fixed-window counters. `hit` counts one event for `subject` in `bucket`
/// and returns `Some(retry_after_secs)` when the limit is exceeded.
#[async_trait]
pub trait RateLimiter: Send + Sync {
    async fn hit(
        &self,
        limit: &RateLimit,
        subject: &str,
        now: i64,
    ) -> Result<Option<i64>, StorageError>;
}

#[derive(Debug, Clone, Copy)]
pub struct RateLimit {
    pub bucket: &'static str,
    pub max: i64,
    pub window_secs: i64,
}

/// Randomness and hashing (CSPRNG, HMAC-SHA-256, SHA-256 in `data/`).
pub trait Crypto: Send + Sync {
    /// Uniform 6-digit code, `"000000"`..=`"999999"`.
    fn new_code(&self) -> String;
    /// Keyed hash of a code, bound to the email.
    fn hash_code(&self, email: &str, code: &str) -> String;
    /// Constant-time check of `code` against [`Crypto::hash_code`] output.
    fn code_matches(&self, email: &str, code: &str, hash: &str) -> bool;
    /// Opaque refresh token (256 random bits, URL-safe).
    fn new_refresh_token(&self) -> String;
    /// Hash under which a refresh token is stored.
    fn hash_token(&self, token: &str) -> String;
    /// New internal id (users, session families).
    fn new_id(&self) -> String;
}

/// Signs access tokens.
pub trait AccessTokens: Send + Sync {
    fn issue(&self, user: &User, now: i64) -> Result<String, String>;
    fn ttl_secs(&self) -> i64;
}

/// Sends the login code email, localized.
#[async_trait]
pub trait CodeMailer: Send + Sync {
    async fn send_code(&self, email: &str, locale: &str, code: &str) -> Result<(), String>;
}

/// Provider sign-ins between start and callback.
#[async_trait]
pub trait PendingLoginRepository: Send + Sync {
    async fn put(&self, login: &PendingLogin) -> Result<(), StorageError>;
    /// Reads and deletes (single use). Expired = `None`.
    async fn take(&self, state_hash: &str, now: i64) -> Result<Option<PendingLogin>, StorageError>;
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Discovery, JWKS or token endpoint unreachable or malformed.
    #[error("provider unavailable: {0}")]
    Unavailable(String),
    /// Code exchange refused or ID token invalid (signature, iss, aud, exp, nonce).
    #[error("provider answer rejected: {0}")]
    Rejected(String),
}

/// One OIDC provider (discovery + JWKS cached in `data/`).
#[async_trait]
pub trait IdentityProvider: Send + Sync {
    /// Authorization URL with fresh `state`, `nonce` and PKCE challenge.
    async fn authorization_request(&self, now: i64) -> Result<AuthorizationRequest, ProviderError>;
    /// Exchanges `code` (with the PKCE verifier) and validates the ID token
    /// against `nonce` and `now`.
    async fn identify(
        &self,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
        now: i64,
    ) -> Result<ProviderIdentity, ProviderError>;
}

/// Configured providers by name (`google`).
pub type Providers = Arc<BTreeMap<String, Arc<dyn IdentityProvider>>>;

/// Everything the use cases need.
#[derive(Clone)]
pub struct Ports {
    pub users: Arc<dyn UserRepository>,
    pub codes: Arc<dyn CodeRepository>,
    pub sessions: Arc<dyn SessionRepository>,
    pub limiter: Arc<dyn RateLimiter>,
    pub crypto: Arc<dyn Crypto>,
    pub tokens: Arc<dyn AccessTokens>,
    pub mailer: Arc<dyn CodeMailer>,
    pub pending_logins: Arc<dyn PendingLoginRepository>,
    pub providers: Providers,
}
