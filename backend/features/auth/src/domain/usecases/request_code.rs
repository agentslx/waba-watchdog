//! Step 1 of sign-in / sign-up: email a fresh 6-digit code. The answer is
//! the same whether an account exists or not (no account enumeration).
//!
//! Each request starts a new Login Attempt: a random token for the
//! browser (cookie), and the code stored under (email, token hash). Only
//! that browser can enter the code (BS-01: strangers cannot burn it).
//!
//! Limits (`docs/runbooks/auth.md`, "Email code limits"):
//! - per client IP;
//! - a Known Device of this email (it signed in with this email before)
//!   has its own budget, so a stranger who floods the email cannot lock
//!   the real user out on their usual browser;
//! - every other client shares the per-email budget (hour + day). It
//!   bounds mail-bombing and slow brute force: at most
//!   `PER_EMAIL_DAY.max * MAX_ATTEMPTS` guesses per email per day.

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::login_code::{CODE_TTL_SECS, LoginCode};
use crate::domain::repositories::{MailError, Ports, RateLimit, StorageError};

/// Codes per email per hour from browsers that are not a Known Device.
pub const PER_EMAIL: RateLimit = RateLimit {
    bucket: "code_email",
    max: 5,
    window_secs: 3600,
};
/// Codes per email per UTC day from browsers that are not a Known Device.
pub const PER_EMAIL_DAY: RateLimit = RateLimit {
    bucket: "code_email_day",
    max: 10,
    window_secs: 86_400,
};
/// Codes per Known Device (instead of the per-email limits).
pub const PER_DEVICE: RateLimit = RateLimit {
    bucket: "code_device",
    max: 10,
    window_secs: 3600,
};
/// Codes per client IP.
pub const PER_IP: RateLimit = RateLimit {
    bucket: "code_ip",
    max: 20,
    window_secs: 3600,
};

/// Longest locale tag looked at; longer = default (`en`).
const MAX_LOCALE: usize = 16;

#[derive(Debug, thiserror::Error)]
pub enum RequestCodeError {
    #[error("malformed email")]
    InvalidEmail,
    #[error("disposable email domain")]
    DisposableEmail,
    #[error("rate limited")]
    RateLimited { retry_after: i64 },
    #[error(transparent)]
    Delivery(#[from] MailError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// One `request-code` call.
pub struct CodeRequest<'a> {
    pub email: &'a str,
    /// UI language of the email; unknown or too long = `en`.
    pub locale: &'a str,
    pub ip: &'a str,
    /// Known Device cookie of the browser, if any.
    pub device: Option<&'a str>,
}

/// The code was emailed.
#[derive(Debug)]
pub struct CodeSent {
    /// Login Attempt token for the browser (HttpOnly cookie); only its
    /// hash is stored.
    pub attempt: String,
    pub expires_in: i64,
}

pub async fn request_code(
    ports: &Ports,
    req: CodeRequest<'_>,
    now: i64,
) -> Result<CodeSent, RequestCodeError> {
    let email = normalize_email(req.email);
    match check_email(&email) {
        EmailVerdict::Allowed => {}
        EmailVerdict::Disposable => return Err(RequestCodeError::DisposableEmail),
        EmailVerdict::Malformed => return Err(RequestCodeError::InvalidEmail),
    }
    let device = req.device.and_then(|t| ports.crypto.device_id(&email, t));
    let mut limits = vec![(&PER_IP, req.ip.to_owned())];
    match device {
        Some(id) => limits.push((&PER_DEVICE, id)),
        None => {
            limits.push((&PER_EMAIL, email.clone()));
            limits.push((&PER_EMAIL_DAY, email.clone()));
        }
    }
    for (limit, subject) in limits {
        if let Some(retry_after) = ports.limiter.hit(limit, &subject, now).await? {
            return Err(RequestCodeError::RateLimited { retry_after });
        }
    }
    let attempt = ports.crypto.new_refresh_token();
    let code = ports.crypto.new_code();
    ports
        .codes
        .put(&LoginCode {
            code_hash: ports.crypto.hash_code(&email, &code),
            attempt_hash: ports.crypto.hash_token(&attempt),
            email: email.clone(),
            created_at: now,
            expires_at: now + CODE_TTL_SECS,
            attempts: 0,
            used: false,
        })
        .await?;
    let locale = if req.locale.len() <= MAX_LOCALE {
        req.locale
    } else {
        "en"
    };
    ports.mailer.send_code(&email, locale, &code).await?;
    Ok(CodeSent {
        attempt,
        expires_in: CODE_TTL_SECS,
    })
}
