//! Two-factor authentication with TOTP (RFC 6238) and recovery codes.
//!
//! - Enrollment (signed-in user): [`start_enrollment`] creates a secret
//!   (pending, 15 min) and returns the `otpauth://` URI + manual key;
//!   [`confirm_enrollment`] checks a code from the app, enables the factor,
//!   hands out 10 recovery codes once (stored hashed), upgrades the current
//!   session to two-factor and ends every other session of the user.
//! - Sign-in: after the first factor, [`sign_in`] starts the session
//!   directly, or (TOTP enabled) a single-use challenge (5 min, 5 entries);
//!   [`verify_challenge`] takes a TOTP or recovery code and starts the
//!   session with `amr = [<first factor>, "otp"]`.
//! - [`regenerate_recovery_codes`] and [`disable`] need a fresh code.
//!
//! A TOTP code is accepted once: its time step must be newer than the last
//! accepted one (replay). Every code check counts against per-user and
//! per-IP limits.

use crate::domain::entities::mfa::{
    AMR_OTP, CHALLENGE_MAX_ATTEMPTS, CHALLENGE_TTL_SECS, ENROLLMENT_TTL_SECS, MfaChallenge,
    RECOVERY_CODE_COUNT, RecoveryCode, SecondFactorCode, TotpFactor,
};
use crate::domain::entities::user::UserRecord;
use crate::domain::repositories::{OtpError, Ports, RateLimit, SigningError, StorageError};
use crate::domain::usecases::sessions::{Session, SessionError, issue_session, revoke};

/// Second-factor code checks per user (all endpoints together).
pub const PER_USER: RateLimit = RateLimit {
    bucket: "mfa_user",
    max: 10,
    window_secs: 600,
};
/// Second-factor code checks per client IP.
pub const PER_IP: RateLimit = RateLimit {
    bucket: "mfa_ip",
    max: 30,
    window_secs: 600,
};

/// Read-check-write rounds when concurrent requests race on one item.
const MAX_RACES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum MfaError {
    #[error("wrong code")]
    InvalidCode,
    /// No, expired or used step-2 challenge.
    #[error("challenge expired")]
    ChallengeExpired,
    #[error("too many wrong entries")]
    TooManyAttempts,
    #[error("rate limited")]
    RateLimited { retry_after: i64 },
    #[error("two-factor authentication already enabled")]
    AlreadyEnabled,
    #[error("two-factor authentication not enabled")]
    NotEnabled,
    /// No pending enrollment, or it expired.
    #[error("enrollment expired")]
    EnrollmentExpired,
    #[error(transparent)]
    Signing(#[from] SigningError),
    #[error(transparent)]
    Otp(#[from] OtpError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<SessionError> for MfaError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::Signing(s) => MfaError::Signing(s),
            SessionError::Storage(s) => MfaError::Storage(s),
            SessionError::Expired => MfaError::ChallengeExpired,
        }
    }
}

/// Result of the first factor.
#[derive(Debug)]
pub enum SignedIn {
    Session(Session),
    /// TOTP enabled: the browser keeps `token` (HttpOnly cookie) for step 2.
    MfaRequired {
        token: String,
        expires_in: i64,
    },
}

/// After a passed first factor `method` (`email`, `google`): a session, or
/// a step-2 challenge when the user has TOTP.
pub async fn sign_in(
    ports: &Ports,
    user: &UserRecord,
    method: &str,
    now: i64,
) -> Result<SignedIn, SessionError> {
    if !ports.totp.is_enabled(&user.id).await? {
        return Ok(SignedIn::Session(
            issue_session(ports, user, &[method], now).await?,
        ));
    }
    let token = ports.crypto.new_refresh_token();
    ports
        .challenges
        .put(&MfaChallenge {
            token_hash: ports.crypto.hash_token(&token),
            user_id: user.id.clone(),
            method: method.to_owned(),
            created_at: now,
            expires_at: now + CHALLENGE_TTL_SECS,
            attempts: 0,
        })
        .await?;
    tracing::info!(user_id = %user.id, "second factor required");
    Ok(SignedIn::MfaRequired {
        token,
        expires_in: CHALLENGE_TTL_SECS,
    })
}

async fn limit(ports: &Ports, limit: &RateLimit, subject: &str, now: i64) -> Result<(), MfaError> {
    match ports.limiter.hit(limit, subject, now).await? {
        Some(retry_after) => Err(MfaError::RateLimited { retry_after }),
        None => Ok(()),
    }
}

/// Step 2 of a sign-in: TOTP or recovery code for the challenge `token`.
pub async fn verify_challenge(
    ports: &Ports,
    token: &str,
    code: &str,
    ip: &str,
    now: i64,
) -> Result<Session, MfaError> {
    limit(ports, &PER_IP, ip, now).await?;
    let hash = ports.crypto.hash_token(token);
    for _ in 0..MAX_RACES {
        let Some(stored) = ports.challenges.get(&hash).await? else {
            return Err(MfaError::ChallengeExpired);
        };
        let challenge = &stored.value;
        if challenge.is_expired(now) {
            return Err(MfaError::ChallengeExpired);
        }
        if challenge.attempts >= CHALLENGE_MAX_ATTEMPTS {
            return Err(MfaError::TooManyAttempts);
        }
        limit(ports, &PER_USER, &challenge.user_id, now).await?;
        // Count the entry first, so parallel guesses cannot exceed the limit.
        let mut next = challenge.clone();
        next.attempts += 1;
        if !ports.challenges.update(&next, &stored.revision).await? {
            continue;
        }
        let passed = match use_code(ports, &next.user_id, code, now).await {
            Ok(passed) => passed,
            // TOTP was disabled meanwhile: this challenge is void.
            Err(MfaError::NotEnabled) => return Err(MfaError::ChallengeExpired),
            Err(e) => return Err(e),
        };
        if !passed {
            return Err(if next.attempts >= CHALLENGE_MAX_ATTEMPTS {
                MfaError::TooManyAttempts
            } else {
                MfaError::InvalidCode
            });
        }
        ports.challenges.delete(&hash).await?;
        let Some(user) = ports.users.get(&next.user_id).await? else {
            return Err(MfaError::ChallengeExpired);
        };
        return Ok(issue_session(ports, &user, &[next.method.as_str(), AMR_OTP], now).await?);
    }
    Err(MfaError::ChallengeExpired)
}

/// Checks `code` against the enabled factor and records its use (TOTP step
/// or recovery code), atomically. `false` = wrong, replayed or used code.
async fn use_code(ports: &Ports, user_id: &str, code: &str, now: i64) -> Result<bool, MfaError> {
    let parsed = SecondFactorCode::parse(code);
    for _ in 0..MAX_RACES {
        let Some(stored) = ports.totp.get(user_id).await? else {
            return Err(MfaError::NotEnabled);
        };
        if !stored.value.enabled {
            return Err(MfaError::NotEnabled);
        }
        let mut next = stored.value.clone();
        let passed = match &parsed {
            Some(SecondFactorCode::Totp(c)) => accept_totp(ports, &mut next, c, now),
            Some(SecondFactorCode::Recovery(c)) => {
                // Check every code (no early exit), then burn the match.
                let mut found = None;
                for (i, rc) in next.recovery_codes.iter().enumerate() {
                    let matches = ports.crypto.recovery_code_matches(user_id, c, &rc.hash);
                    if matches && rc.used_at.is_none() && found.is_none() {
                        found = Some(i);
                    }
                }
                if let Some(i) = found {
                    next.recovery_codes[i].used_at = Some(now);
                    tracing::info!(
                        user_id,
                        left = next.recovery_codes_left(),
                        "recovery code used"
                    );
                }
                found.is_some()
            }
            None => false,
        };
        if !passed {
            return Ok(false);
        }
        if ports.totp.update(&next, &stored.revision).await? {
            return Ok(true);
        }
    }
    Err(StorageError("second factor kept changing during the check".to_owned()).into())
}

/// TOTP `code` valid now (+-1 step) and newer than the last accepted step:
/// records the step in `factor`.
fn accept_totp(ports: &Ports, factor: &mut TotpFactor, code: &str, now: i64) -> bool {
    match ports.otp.matching_step(&factor.secret, code, now) {
        Some(step) if factor.last_used_step.is_none_or(|last| step > last) => {
            factor.last_used_step = Some(step);
            true
        }
        _ => false,
    }
}

fn new_recovery_codes(ports: &Ports, user_id: &str) -> (Vec<String>, Vec<RecoveryCode>) {
    let plain: Vec<String> = (0..RECOVERY_CODE_COUNT)
        .map(|_| ports.crypto.new_recovery_code())
        .collect();
    let stored = plain
        .iter()
        .map(|c| RecoveryCode {
            hash: ports.crypto.hash_recovery_code(user_id, c),
            used_at: None,
        })
        .collect();
    (
        plain.iter().map(|c| format_recovery_code(c)).collect(),
        stored,
    )
}

/// `abcdefghjk` -> `abcde-fghjk` (input accepts both).
fn format_recovery_code(code: &str) -> String {
    let (a, b) = code.split_at(code.len() / 2);
    format!("{a}-{b}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaStatus {
    pub enabled: bool,
    pub recovery_codes_left: usize,
}

pub async fn status(ports: &Ports, user_id: &str) -> Result<MfaStatus, MfaError> {
    let factor = ports.totp.get(user_id).await?.map(|s| s.value);
    Ok(match factor {
        Some(f) if f.enabled => MfaStatus {
            enabled: true,
            recovery_codes_left: f.recovery_codes_left(),
        },
        _ => MfaStatus {
            enabled: false,
            recovery_codes_left: 0,
        },
    })
}

/// What the user adds to the authenticator app. Shown during enrollment
/// only; the secret is never returned afterwards.
#[derive(Debug, Clone)]
pub struct Enrollment {
    pub otpauth_uri: String,
    pub manual_key: String,
    pub expires_in: i64,
}

/// Starts (or restarts, with a new secret) the enrollment of `user`. The
/// pending factor is written only over the row that was read (or none), so
/// a parallel confirm can never be overwritten: an enabled factor stays.
pub async fn start_enrollment(
    ports: &Ports,
    user_id: &str,
    email: &str,
    now: i64,
) -> Result<Enrollment, MfaError> {
    let secret = ports.otp.new_secret();
    let otpauth_uri = ports.otp.uri(&secret, email)?;
    let manual_key = ports.otp.manual_key(&secret);
    let pending = TotpFactor {
        user_id: user_id.to_owned(),
        secret,
        enabled: false,
        created_at: now,
        enabled_at: None,
        pending_expires_at: Some(now + ENROLLMENT_TTL_SECS),
        last_used_step: None,
        recovery_codes: vec![],
    };
    let mut written = false;
    for _ in 0..MAX_RACES {
        let current = ports.totp.get(user_id).await?;
        if current.as_ref().is_some_and(|s| s.value.enabled) {
            return Err(MfaError::AlreadyEnabled);
        }
        let revision = current.as_ref().map(|s| &s.revision);
        if ports.totp.put_pending(&pending, revision).await? {
            written = true;
            break;
        }
    }
    if !written {
        return Err(StorageError("second factor kept changing".to_owned()).into());
    }
    Ok(Enrollment {
        otpauth_uri,
        manual_key,
        expires_in: ENROLLMENT_TTL_SECS,
    })
}

/// Confirms the pending enrollment with a TOTP code. Returns the recovery
/// codes (only now, in plain text). The session `session_id` becomes
/// two-factor; every other session of the user ends.
pub async fn confirm_enrollment(
    ports: &Ports,
    user_id: &str,
    session_id: Option<&str>,
    code: &str,
    ip: &str,
    now: i64,
) -> Result<Vec<String>, MfaError> {
    limit(ports, &PER_IP, ip, now).await?;
    limit(ports, &PER_USER, user_id, now).await?;
    let Some(stored) = ports.totp.get(user_id).await? else {
        return Err(MfaError::EnrollmentExpired);
    };
    if stored.value.enabled {
        return Err(MfaError::AlreadyEnabled);
    }
    if !stored.value.is_pending_valid(now) {
        return Err(MfaError::EnrollmentExpired);
    }
    let mut next = stored.value.clone();
    let Some(SecondFactorCode::Totp(code)) = SecondFactorCode::parse(code) else {
        return Err(MfaError::InvalidCode);
    };
    if !accept_totp(ports, &mut next, &code, now) {
        return Err(MfaError::InvalidCode);
    }
    let (plain, hashed) = new_recovery_codes(ports, user_id);
    next.enabled = true;
    next.enabled_at = Some(now);
    next.pending_expires_at = None;
    next.recovery_codes = hashed;
    if !ports.totp.update(&next, &stored.revision).await? {
        // A parallel confirm or restart won.
        return Err(MfaError::EnrollmentExpired);
    }
    for mut family in ports.sessions.families(user_id).await? {
        if Some(family.id.as_str()) == session_id {
            if family.is_active(now) && !family.amr.iter().any(|m| m == AMR_OTP) {
                family.amr.push(AMR_OTP.to_owned());
                ports.sessions.put_family(&family).await?;
            }
        } else {
            revoke(ports, family).await?;
        }
    }
    tracing::info!(user_id, "two-factor authentication enabled");
    Ok(plain)
}

/// New recovery codes (the old ones stop working), after a fresh code.
pub async fn regenerate_recovery_codes(
    ports: &Ports,
    user_id: &str,
    code: &str,
    ip: &str,
    now: i64,
) -> Result<Vec<String>, MfaError> {
    limit(ports, &PER_IP, ip, now).await?;
    limit(ports, &PER_USER, user_id, now).await?;
    if !use_code(ports, user_id, code, now).await? {
        return Err(MfaError::InvalidCode);
    }
    for _ in 0..MAX_RACES {
        let Some(stored) = ports.totp.get(user_id).await? else {
            return Err(MfaError::NotEnabled);
        };
        let mut next = stored.value.clone();
        let (plain, hashed) = new_recovery_codes(ports, user_id);
        next.recovery_codes = hashed;
        if ports.totp.update(&next, &stored.revision).await? {
            tracing::info!(user_id, "recovery codes regenerated");
            return Ok(plain);
        }
    }
    Err(StorageError("second factor kept changing".to_owned()).into())
}

/// Turns TOTP off after a fresh code. Sessions keep running; their tokens
/// lose `otp` at the next refresh.
pub async fn disable(
    ports: &Ports,
    user_id: &str,
    code: &str,
    ip: &str,
    now: i64,
) -> Result<(), MfaError> {
    limit(ports, &PER_IP, ip, now).await?;
    limit(ports, &PER_USER, user_id, now).await?;
    if !use_code(ports, user_id, code, now).await? {
        return Err(MfaError::InvalidCode);
    }
    ports.totp.delete(user_id).await?;
    tracing::info!(user_id, "two-factor authentication disabled");
    Ok(())
}
