//! Sessions: a family of refresh tokens that starts at one sign-in. Each
//! refresh rotates the token; presenting a used token again (reuse) revokes
//! the whole family, since one copy was stolen.

/// A refresh token lives 30 days unless used (sliding).
pub const REFRESH_TTL_SECS: i64 = 30 * 86_400;
/// A session ends 90 days after sign-in at the latest.
pub const SESSION_MAX_SECS: i64 = 90 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFamily {
    pub id: String,
    pub user_id: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked: bool,
    /// How the session was authenticated (RFC 8176 `amr`): first factor
    /// (`email`, `google`) plus `otp` once a second factor was passed.
    /// Every refresh keeps it.
    pub amr: Vec<String>,
}

impl SessionFamily {
    pub fn is_active(&self, now: i64) -> bool {
        !self.revoked && now < self.expires_at
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshToken {
    /// Hash of the opaque token; the token itself is only in the cookie.
    pub hash: String,
    pub family_id: String,
    pub user_id: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// Rotated already: presenting it again is reuse.
    pub used: bool,
}
