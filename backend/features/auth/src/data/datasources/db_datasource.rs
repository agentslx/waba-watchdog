//! Tables of the `auth` feature (tables API, ADR-0002).
//!
//! - `auth_user`: one item per user (key: user id). Email + platform roles.
//! - `login_identity`: (subject / method) -> user id. For the email code the
//!   subject is the normalized email; for an OIDC provider (method `google`)
//!   the provider's `sub`.
//! - `oidc_pending_login`: provider sign-in between start and callback (key:
//!   SHA-256 of `state`): nonce, PKCE verifier, return URL. TTL 10 min.
//! - `login_code`: pending codes, children of their email (key: email / SHA-256
//!   of the Login Attempt token, the `saas_template_login` cookie). Hashed code,
//!   attempts, used flag. TTL one day after expiry (logic checks `expires_at`).
//! - `session_family`: child of its user (key: user id / family id).
//! - `refresh_token`: key = SHA-256 of the token; points at its family.
//! - `auth_rate_counter`: fixed-window counters (key: bucket:subject / window).
//! - `auth_totp`: the TOTP factor of a user (key: user id). Secret sealed with
//!   `infra-cipher` (AAD = user id + `totp_secret`), last accepted time step,
//!   recovery codes as keyed hashes. Pending enrollments expire (TTL).
//! - `mfa_challenge`: sign-in waiting for the second factor (key: SHA-256 of
//!   the `saas_template_mfa` cookie token): user id, first factor, attempts. TTL 5 min.

use infra_cipher::Sealed;

use infra_db::{Entity, Key};
use serde::{Deserialize, Serialize};

const DAY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRow {
    pub user_id: String,
    pub email: String,
    #[serde(default)]
    pub roles: Vec<String>,
    pub created_at: i64,
}

pub fn user_key(user_id: &str) -> Key {
    Key::single(user_id)
}

impl Entity for UserRow {
    const TABLE: &'static str = "auth_user";
    fn key(&self) -> Key {
        user_key(&self.user_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginIdentityRow {
    pub method: String,
    pub subject: String,
    pub user_id: String,
    pub created_at: i64,
}

pub fn identity_key(method: &str, subject: &str) -> Key {
    Key::new(subject, method)
}

impl Entity for LoginIdentityRow {
    const TABLE: &'static str = "login_identity";
    fn key(&self) -> Key {
        identity_key(&self.method, &self.subject)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginCodeRow {
    pub email: String,
    /// SHA-256 of the Login Attempt token (`saas_template_login` cookie). Empty on
    /// rows from before Login Attempts (never matched).
    #[serde(default)]
    pub attempt_hash: String,
    pub code_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub attempts: u32,
    pub used: bool,
}

/// Codes are children of their email, one per Login Attempt.
pub fn login_code_key(email: &str, attempt_hash: &str) -> Key {
    Key::new(email, attempt_hash)
}

impl Entity for LoginCodeRow {
    const TABLE: &'static str = "login_code";
    fn key(&self) -> Key {
        login_code_key(&self.email, &self.attempt_hash)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at + DAY)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFamilyRow {
    pub user_id: String,
    pub family_id: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked: bool,
    /// Authentication methods (`email`, `google`, `otp`). Absent on rows
    /// written before two-factor authentication.
    #[serde(default)]
    pub amr: Vec<String>,
}

pub fn family_key(user_id: &str, family_id: &str) -> Key {
    Key::new(user_id, family_id)
}

impl Entity for SessionFamilyRow {
    const TABLE: &'static str = "session_family";
    fn key(&self) -> Key {
        family_key(&self.user_id, &self.family_id)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at + DAY)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshTokenRow {
    pub token_hash: String,
    pub family_id: String,
    pub user_id: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub used: bool,
    #[serde(default)]
    pub used_at: Option<i64>,
    /// `token_hash` of the token it was rotated into.
    #[serde(default)]
    pub successor: Option<String>,
    #[serde(default)]
    pub grace_uses: u32,
}

impl Entity for RefreshTokenRow {
    const TABLE: &'static str = "refresh_token";
    fn key(&self) -> Key {
        Key::single(&self.token_hash)
    }
    fn expires_at(&self) -> Option<i64> {
        // Kept a day past expiry so late reuse is still detected.
        Some(self.expires_at + DAY)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingLoginRow {
    pub state_hash: String,
    pub provider: String,
    pub nonce: String,
    pub pkce_verifier: String,
    pub return_to: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// Set by the one callback that used it (single use).
    #[serde(default)]
    pub taken: bool,
}

pub fn pending_login_key(state_hash: &str) -> Key {
    Key::single(state_hash)
}

impl Entity for PendingLoginRow {
    const TABLE: &'static str = "oidc_pending_login";
    fn key(&self) -> Key {
        pending_login_key(&self.state_hash)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateCounterRow {
    /// `<bucket>:<subject>`.
    pub counter: String,
    pub window_start: i64,
    pub window_end: i64,
    pub count: i64,
}

impl Entity for RateCounterRow {
    const TABLE: &'static str = "auth_rate_counter";
    fn key(&self) -> Key {
        Key::new(&self.counter, self.window_start.to_string())
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.window_end + 60)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryCodeRow {
    /// HMAC-SHA-256 (`auth_code_key`) of user id + normalized code.
    pub hash: String,
    #[serde(default)]
    pub used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotpRow {
    pub user_id: String,
    /// Sealed raw secret. Never logged, never returned after enrollment.
    pub secret: Sealed,
    pub enabled: bool,
    pub created_at: i64,
    #[serde(default)]
    pub enabled_at: Option<i64>,
    #[serde(default)]
    pub pending_expires_at: Option<i64>,
    #[serde(default)]
    pub last_used_step: Option<i64>,
    #[serde(default)]
    pub recovery_codes: Vec<RecoveryCodeRow>,
}

pub fn totp_key(user_id: &str) -> Key {
    Key::single(user_id)
}

impl Entity for TotpRow {
    const TABLE: &'static str = "auth_totp";
    fn key(&self) -> Key {
        totp_key(&self.user_id)
    }
    fn expires_at(&self) -> Option<i64> {
        // An unconfirmed enrollment disappears a day after it lapsed.
        (!self.enabled)
            .then_some(self.pending_expires_at)
            .flatten()
            .map(|t| t + DAY)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MfaChallengeRow {
    pub token_hash: String,
    pub user_id: String,
    pub method: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub attempts: u32,
}

impl Entity for MfaChallengeRow {
    const TABLE: &'static str = "mfa_challenge";
    fn key(&self) -> Key {
        Key::single(&self.token_hash)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}
