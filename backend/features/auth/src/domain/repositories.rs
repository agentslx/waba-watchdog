//! Ports of the auth domain. Impls live in `data/`.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use shared_entities::User;

use crate::domain::entities::login_code::LoginCode;
use crate::domain::entities::mfa::{MfaChallenge, TotpFactor};
use crate::domain::entities::oidc::{AuthorizationRequest, PendingLogin, ProviderIdentity};
use crate::domain::entities::session::{RefreshToken, SessionFamily};
use crate::domain::entities::user::{LoginIdentity, UserRecord};

#[derive(Debug, thiserror::Error)]
#[error("storage error: {0}")]
pub struct StorageError(pub String);

/// An access token could not be signed (bad key; never retried).
#[derive(Debug, thiserror::Error)]
#[error("token signing failed: {0}")]
pub struct SigningError(pub String);

/// The TOTP library refused the secret or account (enrollment).
#[derive(Debug, thiserror::Error)]
#[error("TOTP setup failed: {0}")]
pub struct OtpError(pub String);

/// The login code email was not sent.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
    /// Throttling, timeout, provider down: a later request may work.
    #[error("email delivery failed (retryable): {0}")]
    Retryable(String),
    /// Address or sender refused: retrying will not help.
    #[error("email delivery failed (permanent): {0}")]
    Permanent(String),
}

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

/// Pending login codes, one per (email, Login Attempt): a code is only
/// found with the attempt (browser) that asked for it.
#[async_trait]
pub trait CodeRepository: Send + Sync {
    /// Stores the code of its (email, attempt), replacing an older one.
    async fn put(&self, code: &LoginCode) -> Result<(), StorageError>;
    async fn get(
        &self,
        email: &str,
        attempt_hash: &str,
    ) -> Result<Option<Stored<LoginCode>>, StorageError>;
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
    /// New recovery code: 10 lowercase letters/digits (about 50 bits).
    fn new_recovery_code(&self) -> String;
    /// Keyed hash of a normalized recovery code, bound to the user.
    fn hash_recovery_code(&self, user_id: &str, code: &str) -> String;
    /// Constant-time check of `code` against [`Crypto::hash_recovery_code`] output.
    fn recovery_code_matches(&self, user_id: &str, code: &str, hash: &str) -> bool;
    /// New Known Device token for `email`: `<random id>.<keyed MAC>`.
    fn new_device_token(&self, email: &str) -> String;
    /// The device id when `token` came from [`Crypto::new_device_token`]
    /// for this `email` (constant-time check), else `None`.
    fn device_id(&self, email: &str, token: &str) -> Option<String>;
}

/// RFC 6238 TOTP (SHA-1, 6 digits, 30 s steps) over a raw secret.
pub trait Otp: Send + Sync {
    /// New random shared secret (160 bits).
    fn new_secret(&self) -> Vec<u8>;
    /// `otpauth://totp/...` URI for authenticator apps (QR content).
    fn uri(&self, secret: &[u8], account: &str) -> Result<String, OtpError>;
    /// Base32 secret for manual entry.
    fn manual_key(&self, secret: &[u8]) -> String;
    /// Time step (`unix time / 30`) at which `code` is valid around `now`
    /// (current step +-1), compared in constant time. `None` = wrong code.
    fn matching_step(&self, secret: &[u8], code: &str, now: i64) -> Option<i64>;
}

/// The TOTP factor of each user (secret sealed at rest by the impl).
#[async_trait]
pub trait TotpRepository: Send + Sync {
    async fn get(&self, user_id: &str) -> Result<Option<Stored<TotpFactor>>, StorageError>;
    /// The user has an enabled factor (no secret is opened).
    async fn is_enabled(&self, user_id: &str) -> Result<bool, StorageError>;
    /// Writes a new pending enrollment: only if no factor exists
    /// (`replacing` = `None`) or the factor is still at `replacing`.
    /// `false` = lost a race (e.g. a parallel confirm enabled it).
    async fn put_pending(
        &self,
        factor: &TotpFactor,
        replacing: Option<&Revision>,
    ) -> Result<bool, StorageError>;
    /// Writes `factor` if nothing changed since `revision`; `false` = lost a race.
    async fn update(&self, factor: &TotpFactor, revision: &Revision) -> Result<bool, StorageError>;
    async fn delete(&self, user_id: &str) -> Result<(), StorageError>;
}

/// Sign-ins waiting for the second factor.
#[async_trait]
pub trait ChallengeRepository: Send + Sync {
    async fn put(&self, challenge: &MfaChallenge) -> Result<(), StorageError>;
    async fn get(&self, token_hash: &str) -> Result<Option<Stored<MfaChallenge>>, StorageError>;
    /// Writes `challenge` if nothing changed since `revision`; `false` = lost a race.
    async fn update(
        &self,
        challenge: &MfaChallenge,
        revision: &Revision,
    ) -> Result<bool, StorageError>;
    async fn delete(&self, token_hash: &str) -> Result<(), StorageError>;
}

/// Signs access tokens.
pub trait AccessTokens: Send + Sync {
    fn issue(&self, user: &User, now: i64) -> Result<String, SigningError>;
    fn ttl_secs(&self) -> i64;
}

/// Sends the login code email, localized.
#[async_trait]
pub trait CodeMailer: Send + Sync {
    async fn send_code(&self, email: &str, locale: &str, code: &str) -> Result<(), MailError>;
}

/// Provider sign-ins between start and callback.
#[async_trait]
pub trait PendingLoginRepository: Send + Sync {
    async fn put(&self, login: &PendingLogin) -> Result<(), StorageError>;
    /// Takes the pending login (single use, atomic: of two parallel calls
    /// only one gets it). Expired or already taken = `None`.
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
    pub totp: Arc<dyn TotpRepository>,
    pub challenges: Arc<dyn ChallengeRepository>,
    pub otp: Arc<dyn Otp>,
}
