//! Sessions: start (after a verified code), refresh with rotation, a short
//! grace window for parallel tabs and reuse
//! detection, logout (this session), logout-all (every session of the user).
//!
//! Access tokens stay valid until they expire (15 min); revocation stops the
//! next refresh.

use crate::domain::entities::session::{
    REFRESH_TTL_SECS, RefreshToken, SESSION_MAX_SECS, SessionFamily,
};
use crate::domain::entities::user::UserRecord;
use crate::domain::repositories::{Ports, StorageError, Stored};

/// What the client gets: an access token for `Authorization: Bearer` and a
/// refresh token for the HttpOnly cookie.
#[derive(Debug, Clone)]
pub struct Session {
    pub access_token: String,
    pub expires_in: i64,
    /// `None`: keep the cookie the browser has (grace refresh of a token
    /// another tab just rotated).
    pub refresh_token: Option<String>,
    /// Cookie lifetime (seconds from now).
    pub refresh_expires_in: i64,
    pub user: UserRecord,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// No, unknown, expired, revoked or reused refresh token.
    #[error("session expired")]
    Expired,
    #[error("token signing failed: {0}")]
    Signing(String),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// New session family for `user` (sign-in).
pub async fn issue_session(
    ports: &Ports,
    user: &UserRecord,
    now: i64,
) -> Result<Session, SessionError> {
    let family = SessionFamily {
        id: ports.crypto.new_id(),
        user_id: user.id.clone(),
        created_at: now,
        expires_at: now + SESSION_MAX_SECS,
        revoked: false,
    };
    ports.sessions.put_family(&family).await?;
    let (plain, token) = new_refresh_token(ports, &family, now);
    ports.sessions.put_token(&token).await?;
    session(ports, user, Some((plain, &token)), now)
}

/// A fresh, unused refresh token of `family` (not stored yet).
fn new_refresh_token(ports: &Ports, family: &SessionFamily, now: i64) -> (String, RefreshToken) {
    let plain = ports.crypto.new_refresh_token();
    let token = RefreshToken {
        hash: ports.crypto.hash_token(&plain),
        family_id: family.id.clone(),
        user_id: family.user_id.clone(),
        created_at: now,
        expires_at: (now + REFRESH_TTL_SECS).min(family.expires_at),
        used: false,
        used_at: None,
        successor: None,
        grace_uses: 0,
    };
    (plain, token)
}

/// Access token for `user`, plus the refresh token for the cookie if one
/// was issued.
fn session(
    ports: &Ports,
    user: &UserRecord,
    refresh: Option<(String, &RefreshToken)>,
    now: i64,
) -> Result<Session, SessionError> {
    let access_token = ports
        .tokens
        .issue(&user.to_user(), now)
        .map_err(SessionError::Signing)?;
    let (refresh_token, refresh_expires_in) = match refresh {
        Some((plain, token)) => (Some(plain), token.expires_at - now),
        None => (None, 0),
    };
    Ok(Session {
        access_token,
        expires_in: ports.tokens.ttl_secs(),
        refresh_token,
        refresh_expires_in,
        user: user.clone(),
    })
}

async fn revoke(ports: &Ports, mut family: SessionFamily) -> Result<(), StorageError> {
    if !family.revoked {
        family.revoked = true;
        ports.sessions.put_family(&family).await?;
    }
    Ok(())
}

/// A presented refresh token that is current: unused, unexpired, in an
/// active family. A used one means reuse: its family is revoked.
async fn current(
    ports: &Ports,
    refresh_token: &str,
    now: i64,
) -> Result<(Stored<RefreshToken>, SessionFamily), SessionError> {
    let hash = ports.crypto.hash_token(refresh_token);
    let Some(stored) = ports.sessions.token(&hash).await? else {
        return Err(SessionError::Expired);
    };
    let token = &stored.value;
    let Some(family) = ports
        .sessions
        .family(&token.user_id, &token.family_id)
        .await?
    else {
        return Err(SessionError::Expired);
    };
    if token.used {
        tracing::warn!(user_id = %token.user_id, family_id = %family.id, "refresh token reuse: session revoked");
        revoke(ports, family).await?;
        return Err(SessionError::Expired);
    }
    if !family.is_active(now) || now >= token.expires_at {
        return Err(SessionError::Expired);
    }
    Ok((stored, family))
}

/// Rotates the refresh token and issues a fresh access token. Roles and
/// email are re-read from the user record, so a role change applies here.
///
/// Grace window (parallel tabs): a token rotated at most
/// `REFRESH_GRACE_SECS` ago whose successor is still unused gets an access
/// token of the same session, no new refresh token, at most
/// `REFRESH_GRACE_MAX_USES` times. Any other use of a rotated token is
/// reuse and revokes the family.
pub async fn refresh(
    ports: &Ports,
    refresh_token: &str,
    now: i64,
) -> Result<Session, SessionError> {
    let hash = ports.crypto.hash_token(refresh_token);
    // Optimistic writes: a lost race re-reads (the winner's write decides).
    for _ in 0..3 {
        let Some(stored) = ports.sessions.token(&hash).await? else {
            return Err(SessionError::Expired);
        };
        let token = &stored.value;
        let Some(family) = ports
            .sessions
            .family(&token.user_id, &token.family_id)
            .await?
        else {
            return Err(SessionError::Expired);
        };
        if !family.is_active(now) || now >= token.expires_at {
            return Err(SessionError::Expired);
        }
        if token.used {
            if !grace_allowed(ports, token, now).await? {
                tracing::warn!(user_id = %token.user_id, family_id = %family.id, "refresh token reuse: session revoked");
                revoke(ports, family).await?;
                return Err(SessionError::Expired);
            }
            let mut graced = token.clone();
            graced.grace_uses += 1;
            if !ports
                .sessions
                .update_token(&graced, &stored.revision)
                .await?
            {
                continue;
            }
            tracing::info!(user_id = %token.user_id, "refresh within grace window: access token only");
            let user = user_of(ports, &family).await?;
            return session(ports, &user, None, now);
        }
        // Successor first: if marking the old token loses a race, the
        // unknown successor row is never presented and just expires.
        let (plain, next) = new_refresh_token(ports, &family, now);
        ports.sessions.put_token(&next).await?;
        let mut used = token.clone();
        used.used = true;
        used.used_at = Some(now);
        used.successor = Some(next.hash.clone());
        if !ports.sessions.update_token(&used, &stored.revision).await? {
            continue;
        }
        let user = user_of(ports, &family).await?;
        return session(ports, &user, Some((plain, &next)), now);
    }
    Err(SessionError::Expired)
}

/// Rotated `token` may still be redeemed: in its grace window and its
/// successor not used yet (else the real client moved on: a replay).
async fn grace_allowed(
    ports: &Ports,
    token: &RefreshToken,
    now: i64,
) -> Result<bool, StorageError> {
    if !token.in_grace(now) {
        return Ok(false);
    }
    let Some(successor) = &token.successor else {
        return Ok(false);
    };
    Ok(ports
        .sessions
        .token(successor)
        .await?
        .is_some_and(|s| !s.value.used))
}

async fn user_of(ports: &Ports, family: &SessionFamily) -> Result<UserRecord, SessionError> {
    ports
        .users
        .get(&family.user_id)
        .await?
        .ok_or(SessionError::Expired)
}

/// Ends the session of this refresh token. Unknown token: nothing to do.
pub async fn logout(ports: &Ports, refresh_token: &str, now: i64) -> Result<(), SessionError> {
    match current(ports, refresh_token, now).await {
        Ok((_, family)) => Ok(revoke(ports, family).await?),
        Err(SessionError::Expired) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Ends every session of the user who holds this refresh token.
pub async fn logout_all(ports: &Ports, refresh_token: &str, now: i64) -> Result<(), SessionError> {
    let (_, family) = current(ports, refresh_token, now).await?;
    for f in ports.sessions.families(&family.user_id).await? {
        revoke(ports, f).await?;
    }
    tracing::info!(user_id = %family.user_id, "all sessions revoked");
    Ok(())
}
