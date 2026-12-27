//! Sign-in with an OIDC provider (Google): authorization code flow with
//! PKCE, `state` (bound to the browser by a cookie) and `nonce`.
//!
//! 1. [`start`]: check the provider and the return URL (app or admin origin
//!    only), store a [`PendingLogin`] (10 min, single use), redirect.
//! 2. [`finish`]: the callback. Same browser (cookie == `state`), pending
//!    login found, code exchanged, ID token valid (signature, iss, aud, exp,
//!    nonce), `email_verified` true, email not disposable. Then the user:
//!    - Login Identity (provider, sub) exists -> that user;
//!    - else a user with this email (email Login Identity) -> link the new
//!      Login Identity to it;
//!    - else a new user with two Login Identities: (provider, sub) and
//!      (email, address), since the address is verified; a later email-code
//!      sign-in finds the same user.
//!
//! Then the same session as the email-code flow (or its step-2 challenge
//! when the user has TOTP).

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::oidc::{
    PENDING_LOGIN_TTL_SECS, PendingLogin, ProviderIdentity, is_allowed_return_url,
};
use crate::domain::entities::user::{LoginIdentity, METHOD_EMAIL, UserRecord};
use crate::domain::repositories::{
    CreateOutcome, Ports, ProviderError, RateLimit, SigningError, StorageError,
};
use crate::domain::usecases::mfa::{SignedIn, sign_in};
use crate::domain::usecases::sessions::SessionError;

/// Provider sign-in starts per client IP.
pub const START_PER_IP: RateLimit = RateLimit {
    bucket: "oidc_start_ip",
    max: 30,
    window_secs: 600,
};

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("unknown provider")]
    UnknownProvider,
    #[error("return URL not allowed")]
    InvalidReturnUrl,
    #[error("rate limited")]
    RateLimited { retry_after: i64 },
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub struct Started {
    /// Provider authorization URL to redirect to.
    pub url: String,
    /// Raw `state`, for the browser-binding cookie.
    pub state: String,
}

pub async fn start(
    ports: &Ports,
    provider: &str,
    return_to: &str,
    allowed_origins: &[String],
    ip: &str,
    now: i64,
) -> Result<Started, StartError> {
    let Some(idp) = ports.providers.get(provider) else {
        return Err(StartError::UnknownProvider);
    };
    if !is_allowed_return_url(return_to, allowed_origins) {
        return Err(StartError::InvalidReturnUrl);
    }
    if let Some(retry_after) = ports.limiter.hit(&START_PER_IP, ip, now).await? {
        return Err(StartError::RateLimited { retry_after });
    }
    let req = idp.authorization_request(now).await?;
    ports
        .pending_logins
        .put(&PendingLogin {
            state_hash: ports.crypto.hash_token(&req.state),
            provider: provider.to_owned(),
            nonce: req.nonce,
            pkce_verifier: req.pkce_verifier,
            return_to: return_to.to_owned(),
            created_at: now,
            expires_at: now + PENDING_LOGIN_TTL_SECS,
        })
        .await?;
    Ok(Started {
        url: req.url,
        state: req.state,
    })
}

/// What the provider sent to the callback.
pub struct Callback<'a> {
    pub state: Option<&'a str>,
    pub code: Option<&'a str>,
    /// OAuth `error` (`access_denied` = the user cancelled).
    pub error: Option<&'a str>,
    /// `state` from the browser-binding cookie.
    pub cookie_state: Option<&'a str>,
}

#[derive(Debug, thiserror::Error)]
pub enum FailReason {
    #[error("cancelled by the user")]
    Cancelled,
    #[error("email not verified by the provider")]
    UnverifiedEmail,
    #[error("disposable email")]
    DisposableEmail,
    /// Missing, unknown, expired, reused or foreign `state`.
    #[error("invalid state")]
    InvalidState,
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Signing(#[from] SigningError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl From<SessionError> for FailReason {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::Signing(s) => FailReason::Signing(s),
            SessionError::Storage(s) => FailReason::Storage(s),
            SessionError::Expired => FailReason::InvalidState,
        }
    }
}

#[derive(Debug)]
pub struct Failed {
    pub reason: FailReason,
    /// Where to send the browser, when the pending login was found.
    pub return_to: Option<String>,
}

pub struct Finished {
    /// A session, or the step-2 challenge when the user has TOTP.
    pub outcome: SignedIn,
    pub new_user: bool,
    pub return_to: String,
}

pub async fn finish(
    ports: &Ports,
    provider: &str,
    callback: Callback<'_>,
    now: i64,
) -> Result<Finished, Failed> {
    let fail = |reason: FailReason, return_to: Option<&str>| Failed {
        reason,
        return_to: return_to.map(str::to_owned),
    };
    let Some(state) = callback.state.filter(|s| !s.is_empty()) else {
        return Err(fail(FailReason::InvalidState, None));
    };
    let pending = ports
        .pending_logins
        .take(&ports.crypto.hash_token(state), now)
        .await
        .map_err(|e| fail(e.into(), None))?;
    let Some(pending) = pending.filter(|p| p.provider == provider) else {
        return Err(fail(FailReason::InvalidState, None));
    };
    let back = Some(pending.return_to.as_str());
    // Login CSRF: the callback must come from the browser that started.
    if callback.cookie_state != Some(state) {
        return Err(fail(FailReason::InvalidState, back));
    }
    if let Some(error) = callback.error {
        let reason = if error == "access_denied" {
            FailReason::Cancelled
        } else {
            ProviderError::Rejected(format!("provider error {error}")).into()
        };
        return Err(fail(reason, back));
    }
    let Some(code) = callback.code.filter(|c| !c.is_empty()) else {
        return Err(fail(
            ProviderError::Rejected("no code".to_owned()).into(),
            back,
        ));
    };
    let idp = ports
        .providers
        .get(provider)
        .ok_or_else(|| fail(FailReason::InvalidState, back))?;
    let identity = idp
        .identify(code, &pending.pkce_verifier, &pending.nonce, now)
        .await
        .map_err(|e| fail(e.into(), back))?;
    let email = verified_email(&identity).map_err(|r| fail(r, back))?;
    let (user, new_user) = find_or_link_user(ports, provider, &identity.subject, &email, now)
        .await
        .map_err(|e| fail(e.into(), back))?;
    let outcome = sign_in(ports, &user, provider, now)
        .await
        .map_err(|e| fail(e.into(), back))?;
    Ok(Finished {
        outcome,
        new_user,
        return_to: pending.return_to,
    })
}

fn verified_email(identity: &ProviderIdentity) -> Result<String, FailReason> {
    let Some(email) = identity.email.as_deref() else {
        return Err(FailReason::UnverifiedEmail);
    };
    if !identity.email_verified {
        return Err(FailReason::UnverifiedEmail);
    }
    let email = normalize_email(email);
    match check_email(&email) {
        EmailVerdict::Malformed => {
            Err(ProviderError::Rejected("malformed email claim".to_owned()).into())
        }
        EmailVerdict::Disposable => Err(FailReason::DisposableEmail),
        _ => Ok(email),
    }
}

/// Rounds when a concurrent first sign-in races us.
const MAX_RACES: usize = 3;

/// The user of (method, subject); else the user with this verified email,
/// linked; else a new user (`true`).
pub async fn find_or_link_user(
    ports: &Ports,
    method: &str,
    subject: &str,
    email: &str,
    now: i64,
) -> Result<(UserRecord, bool), StorageError> {
    for _ in 0..MAX_RACES {
        if let Some(user) = ports.users.by_identity(method, subject).await? {
            return Ok((user, false));
        }
        let identity = |user_id: &str| LoginIdentity {
            method: method.to_owned(),
            subject: subject.to_owned(),
            user_id: user_id.to_owned(),
            created_at: now,
        };
        if let Some(user) = ports.users.by_identity(METHOD_EMAIL, email).await? {
            match ports.users.link(&identity(&user.id)).await? {
                CreateOutcome::Created => {
                    tracing::info!(user_id = %user.id, method, "login identity linked");
                    return Ok((user, false));
                }
                CreateOutcome::AlreadyExists => continue,
            }
        }
        let user = UserRecord {
            id: ports.crypto.new_id(),
            email: email.to_owned(),
            roles: vec![],
            created_at: now,
        };
        let email_identity = LoginIdentity {
            method: METHOD_EMAIL.to_owned(),
            subject: email.to_owned(),
            user_id: user.id.clone(),
            created_at: now,
        };
        match ports
            .users
            .create(&user, &[identity(&user.id), email_identity])
            .await?
        {
            CreateOutcome::Created => {
                tracing::info!(user_id = %user.id, method, "user created");
                return Ok((user, true));
            }
            CreateOutcome::AlreadyExists => continue,
        }
    }
    Err(StorageError(
        "login identity kept changing during sign-in".to_owned(),
    ))
}
