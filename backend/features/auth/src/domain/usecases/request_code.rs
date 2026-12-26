//! Step 1 of sign-in / sign-up: email a fresh 6-digit code. The answer is
//! the same whether an account exists or not (no account enumeration).

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::login_code::{CODE_TTL_SECS, LoginCode};
use crate::domain::repositories::{Ports, RateLimit, StorageError};

/// Codes per email (also stops mail-bombing one inbox).
pub const PER_EMAIL: RateLimit = RateLimit {
    bucket: "code_email",
    max: 5,
    window_secs: 3600,
};
/// Codes per client IP.
pub const PER_IP: RateLimit = RateLimit {
    bucket: "code_ip",
    max: 20,
    window_secs: 3600,
};

#[derive(Debug, thiserror::Error)]
pub enum RequestCodeError {
    #[error("malformed email")]
    InvalidEmail,
    #[error("disposable email domain")]
    DisposableEmail,
    #[error("rate limited")]
    RateLimited { retry_after: i64 },
    #[error("email delivery failed: {0}")]
    Delivery(String),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub async fn request_code(
    ports: &Ports,
    email: &str,
    locale: &str,
    ip: &str,
    now: i64,
) -> Result<(), RequestCodeError> {
    let email = normalize_email(email);
    match check_email(&email) {
        EmailVerdict::Allowed => {}
        EmailVerdict::Disposable => return Err(RequestCodeError::DisposableEmail),
        EmailVerdict::Malformed => return Err(RequestCodeError::InvalidEmail),
    }
    for (limit, subject) in [(&PER_IP, ip), (&PER_EMAIL, email.as_str())] {
        if let Some(retry_after) = ports.limiter.hit(limit, subject, now).await? {
            return Err(RequestCodeError::RateLimited { retry_after });
        }
    }
    let code = ports.crypto.new_code();
    ports
        .codes
        .put(&LoginCode {
            code_hash: ports.crypto.hash_code(&email, &code),
            email: email.clone(),
            created_at: now,
            expires_at: now + CODE_TTL_SECS,
            attempts: 0,
            used: false,
        })
        .await?;
    ports
        .mailer
        .send_code(&email, locale, &code)
        .await
        .map_err(RequestCodeError::Delivery)
}
