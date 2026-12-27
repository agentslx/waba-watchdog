//! Request and response bodies of the `auth` API.

use serde::{Deserialize, Serialize};

use crate::domain::usecases::sessions::Session;

#[derive(Deserialize)]
pub struct RequestCode {
    pub email: String,
    /// UI language of the email (`en`, `vi`, ...). Unknown -> `en`.
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Deserialize)]
pub struct VerifyCode {
    pub email: String,
    pub code: String,
}

/// `GET /auth/oidc/{provider}/start`.
#[derive(Deserialize)]
pub struct OidcStart {
    pub return_to: Option<String>,
}

/// What the provider appends to the callback URL.
#[derive(Deserialize)]
pub struct OidcCallback {
    pub state: Option<String>,
    pub code: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct CodeSent {
    pub status: &'static str,
}

#[derive(Serialize)]
pub struct SessionUser {
    pub id: String,
    pub email: String,
    pub roles: Vec<String>,
}

/// Access token + who it belongs to. The refresh token is only in the cookie.
#[derive(Serialize)]
pub struct SessionResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub user: SessionUser,
    pub new_user: bool,
}

impl SessionResponse {
    pub fn new(session: &Session, new_user: bool) -> Self {
        SessionResponse {
            access_token: session.access_token.clone(),
            token_type: "Bearer",
            expires_in: session.expires_in,
            user: SessionUser {
                id: session.user.id.clone(),
                email: session.user.email.clone(),
                roles: session.user.roles.clone(),
            },
            new_user,
        }
    }
}

/// `verify-code` when the user has TOTP: step 2 needed. The challenge
/// token is only in the HttpOnly cookie `waba_mfa`.
#[derive(Serialize)]
pub struct MfaRequired {
    pub mfa_required: bool,
    /// Seconds left for step 2.
    pub expires_in: i64,
}

/// A TOTP code (6 digits) or a recovery code.
#[derive(Deserialize)]
pub struct MfaCode {
    pub code: String,
}

#[derive(Serialize)]
pub struct MfaStatusBody {
    pub enabled: bool,
    pub recovery_codes_left: usize,
}

/// Enrollment: shown once, never again after confirm.
#[derive(Serialize)]
pub struct EnrollmentBody {
    /// `otpauth://totp/...` (QR content).
    pub otpauth_uri: String,
    /// Base32 secret for manual entry.
    pub manual_key: String,
    pub expires_in: i64,
}

#[derive(Serialize)]
pub struct RecoveryCodesBody {
    pub recovery_codes: Vec<String>,
}

#[derive(Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
}
