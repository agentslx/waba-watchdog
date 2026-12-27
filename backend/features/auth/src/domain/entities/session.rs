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
    /// Rotated already: presenting it again is reuse (outside the grace
    /// window).
    pub used: bool,
    /// Unix seconds of the rotation.
    pub used_at: Option<i64>,
    /// Hash of the token it was rotated into.
    pub successor: Option<String>,
    /// Access tokens handed out for it during the grace window.
    pub grace_uses: u32,
}

/// Two tabs refreshing at nearly the same time present the same token: the
/// later one, within this many seconds of the rotation, gets an access
/// token of the same session (no new refresh token) instead of a reuse
/// revocation. Only while the successor token is unused.
pub const REFRESH_GRACE_SECS: i64 = 30;
/// At most this many grace access tokens per rotated token; one more is
/// reuse.
pub const REFRESH_GRACE_MAX_USES: u32 = 3;

impl RefreshToken {
    /// Within the grace window of its rotation, with grace uses left.
    pub fn in_grace(&self, now: i64) -> bool {
        self.used
            && self.grace_uses < REFRESH_GRACE_MAX_USES
            && self
                .used_at
                .is_some_and(|at| now >= at && now - at <= REFRESH_GRACE_SECS)
    }
}
