//! Second factor (CONTEXT.md: Two-Factor Authentication): a TOTP
//! authenticator app (RFC 6238) plus one-time recovery codes, and the
//! pending sign-in that waits for it after the first factor.

use std::fmt;

/// RFC 6238 time step.
pub const TOTP_STEP_SECS: i64 = 30;
/// A started enrollment must be confirmed within this time.
pub const ENROLLMENT_TTL_SECS: i64 = 15 * 60;
/// Recovery codes handed out per enrollment / regeneration.
pub const RECOVERY_CODE_COUNT: usize = 10;
/// Step 2 of a sign-in must happen within this time.
pub const CHALLENGE_TTL_SECS: i64 = 5 * 60;
/// Wrong entries per step-2 challenge; then the user signs in again.
pub const CHALLENGE_MAX_ATTEMPTS: u32 = 5;

/// `amr` value of a passed second factor (RFC 8176 `otp`).
pub use shared_entities::user::AMR_OTP;

/// One recovery code, stored as a keyed hash only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryCode {
    pub hash: String,
    pub used_at: Option<i64>,
}

/// The TOTP factor of a user: pending (enrollment started) or enabled.
#[derive(Clone, PartialEq, Eq)]
pub struct TotpFactor {
    pub user_id: String,
    /// Raw shared secret (20 random bytes). Sealed at rest in `data/`.
    pub secret: Vec<u8>,
    pub enabled: bool,
    pub created_at: i64,
    pub enabled_at: Option<i64>,
    /// Pending only: the enrollment is void after this.
    pub pending_expires_at: Option<i64>,
    /// Highest time step accepted so far (RFC 6238 5.2: a code is accepted
    /// once). Codes of this step or older are refused.
    pub last_used_step: Option<i64>,
    pub recovery_codes: Vec<RecoveryCode>,
}

impl fmt::Debug for TotpFactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TotpFactor")
            .field("user_id", &self.user_id)
            .field("secret", &"***")
            .field("enabled", &self.enabled)
            .field("last_used_step", &self.last_used_step)
            .finish_non_exhaustive()
    }
}

impl TotpFactor {
    pub fn is_pending_valid(&self, now: i64) -> bool {
        !self.enabled && self.pending_expires_at.is_some_and(|t| now < t)
    }

    pub fn recovery_codes_left(&self) -> usize {
        self.recovery_codes
            .iter()
            .filter(|c| c.used_at.is_none())
            .count()
    }
}

/// Sign-in waiting for the second factor. Keyed by the hash of a random
/// token that only the browser holds (HttpOnly cookie). Single use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaChallenge {
    pub token_hash: String,
    pub user_id: String,
    /// First factor that was passed (`email`, `google`, ...): the session's
    /// `amr` starts with it.
    pub method: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub attempts: u32,
}

impl MfaChallenge {
    pub fn is_expired(&self, now: i64) -> bool {
        now >= self.expires_at
    }
}

/// A 6-digit TOTP code, or else a recovery code (normalized: lowercase,
/// letters and digits only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecondFactorCode {
    Totp(String),
    Recovery(String),
}

impl SecondFactorCode {
    /// `None` for empty or absurd input.
    pub fn parse(input: &str) -> Option<Self> {
        let compact: String = input
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        if compact.is_empty() || compact.len() > 32 {
            return None;
        }
        if compact.len() == 6 && compact.bytes().all(|b| b.is_ascii_digit()) {
            return Some(SecondFactorCode::Totp(compact));
        }
        if !compact.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        Some(SecondFactorCode::Recovery(compact.to_ascii_lowercase()))
    }
}
