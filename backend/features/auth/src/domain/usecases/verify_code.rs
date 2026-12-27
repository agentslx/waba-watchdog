//! Step 2: check the code of this browser's Login Attempt. On the first
//! success for an email, create the user and its email Login Identity; then
//! start a session (or, with TOTP enabled, the step-2 challenge of
//! `mfa.rs`). A passed code also makes the browser a Known Device of the
//! email (own `request-code` budget, see `request_code.rs`).

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::login_code::MAX_ATTEMPTS;
use crate::domain::entities::user::{LoginIdentity, METHOD_EMAIL, UserRecord};
use crate::domain::repositories::{CreateOutcome, Ports, RateLimit, SigningError, StorageError};
use crate::domain::usecases::mfa::{SignedIn, sign_in};
use crate::domain::usecases::sessions::SessionError;

/// Code entries per client IP (on top of the per-code attempt limit).
pub const PER_IP: RateLimit = RateLimit {
    bucket: "verify_ip",
    max: 30,
    window_secs: 600,
};

/// Read-check-write rounds when concurrent entries race on one code.
const MAX_RACES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("malformed email")]
    InvalidEmail,
    #[error("wrong code")]
    InvalidCode,
    /// Expired, used, replaced, never requested, or asked for by another
    /// browser (no or other Login Attempt).
    #[error("no valid code")]
    CodeExpired,
    #[error("too many wrong entries")]
    TooManyAttempts,
    #[error("rate limited")]
    RateLimited { retry_after: i64 },
    #[error(transparent)]
    Signing(#[from] SigningError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<SessionError> for VerifyError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::Signing(s) => VerifyError::Signing(s),
            SessionError::Storage(s) => VerifyError::Storage(s),
            SessionError::Expired => VerifyError::CodeExpired,
        }
    }
}

pub struct Verified {
    /// A session, or the step-2 challenge when the user has TOTP.
    pub outcome: SignedIn,
    pub new_user: bool,
    /// Known Device token of this email for the browser (cookie).
    pub device: String,
}

/// One `verify-code` call.
pub struct CodeEntry<'a> {
    pub email: &'a str,
    pub code: &'a str,
    /// Login Attempt token from the browser's cookie.
    pub attempt: Option<&'a str>,
    pub ip: &'a str,
}

pub async fn verify_code(
    ports: &Ports,
    entry: CodeEntry<'_>,
    now: i64,
) -> Result<Verified, VerifyError> {
    let email = normalize_email(entry.email);
    if check_email(&email) == EmailVerdict::Malformed {
        return Err(VerifyError::InvalidEmail);
    }
    if let Some(retry_after) = ports.limiter.hit(&PER_IP, entry.ip, now).await? {
        return Err(VerifyError::RateLimited { retry_after });
    }
    // No attempt = this browser asked for no code: nothing to check or count.
    let Some(attempt) = entry.attempt else {
        return Err(VerifyError::CodeExpired);
    };
    let attempt_hash = ports.crypto.hash_token(attempt);
    let code = entry.code.trim();
    for _ in 0..MAX_RACES {
        let Some(stored) = ports.codes.get(&email, &attempt_hash).await? else {
            return Err(VerifyError::CodeExpired);
        };
        let pending = &stored.value;
        if pending.used || pending.is_expired(now) {
            return Err(VerifyError::CodeExpired);
        }
        if pending.is_locked() {
            return Err(VerifyError::TooManyAttempts);
        }
        let well_formed = code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit());
        let matches = well_formed && ports.crypto.code_matches(&email, code, &pending.code_hash);
        // Count the entry before answering, so parallel guesses cannot
        // exceed MAX_ATTEMPTS comparisons.
        let mut next = pending.clone();
        next.attempts += 1;
        next.used = matches;
        if !ports.codes.update(&next, &stored.revision).await? {
            continue;
        }
        if !matches {
            return Err(if next.attempts >= MAX_ATTEMPTS {
                VerifyError::TooManyAttempts
            } else {
                VerifyError::InvalidCode
            });
        }
        let (user, new_user) = find_or_create_user(ports, &email, now).await?;
        let outcome = sign_in(ports, &user, METHOD_EMAIL, now).await?;
        return Ok(Verified {
            outcome,
            new_user,
            device: ports.crypto.new_device_token(&email),
        });
    }
    Err(VerifyError::CodeExpired)
}

/// The user with this email Login Identity, created if new (`true`).
pub async fn find_or_create_user(
    ports: &Ports,
    email: &str,
    now: i64,
) -> Result<(UserRecord, bool), StorageError> {
    if let Some(user) = ports.users.by_identity(METHOD_EMAIL, email).await? {
        return Ok((user, false));
    }
    let user = UserRecord {
        id: ports.crypto.new_id(),
        email: email.to_owned(),
        roles: vec![],
        created_at: now,
    };
    let identity = LoginIdentity {
        method: METHOD_EMAIL.to_owned(),
        subject: email.to_owned(),
        user_id: user.id.clone(),
        created_at: now,
    };
    match ports.users.create(&user, &[identity]).await? {
        CreateOutcome::Created => {
            tracing::info!(user_id = %user.id, "user created");
            Ok((user, true))
        }
        CreateOutcome::AlreadyExists => ports
            .users
            .by_identity(METHOD_EMAIL, email)
            .await?
            .map(|u| (u, false))
            .ok_or_else(|| StorageError("identity vanished after create race".to_owned())),
    }
}
