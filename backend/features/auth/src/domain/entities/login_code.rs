//! A pending email login code. One per Login Attempt: `request-code` gives
//! the browser a random attempt token (HttpOnly cookie `saas_template_login`); the
//! code is stored under (email, hash of that token), so only the browser
//! that asked for it can enter guesses. Other clients can neither use nor
//! lock it (`docs/runbooks/auth.md`, "Email code limits").

/// Code lifetime (design.md: 10-minute expiry).
pub const CODE_TTL_SECS: i64 = 10 * 60;
/// Wrong entries allowed per code; then a new code is needed.
pub const MAX_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginCode {
    /// Normalized email.
    pub email: String,
    /// Hash of the Login Attempt token (the browser's `saas_template_login` cookie).
    pub attempt_hash: String,
    /// Keyed hash of the code; the code itself is never stored.
    pub code_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// Entries so far (right or wrong).
    pub attempts: u32,
    /// Set by the successful entry.
    pub used: bool,
}

impl LoginCode {
    pub fn is_expired(&self, now: i64) -> bool {
        now >= self.expires_at
    }

    pub fn is_locked(&self) -> bool {
        self.attempts >= MAX_ATTEMPTS
    }
}
