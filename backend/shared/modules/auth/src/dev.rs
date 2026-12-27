//! Dev-only auth (`AUTH_MODE=dev`) so the app and backend run locally without
//! signing keys or the `auth` Lambda. NOT a security boundary: anyone can mint a token.
//!
//! Token = `dev.` + base64url (no padding) of a JSON object:
//! `{"sub":"dev_you_example_com","email":"you@example.com","email_verified":true,"role":"admin"}`
//! (`role` optional). The app's dev auth mode builds the same token.
//! [`crate::from_env`] refuses this mode when `APP_ENV=prod` or on AWS Lambda.
//! A dev token without `amr` counts as two-factor (`["dev","otp"]`), so the
//! admin guard lets it through: local dev skips TOTP.

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::claims::UserClaims;
use crate::{AuthError, TokenVerifier, User};

pub const DEV_TOKEN_PREFIX: &str = "dev.";

pub struct DevTokenVerifier;

impl DevTokenVerifier {
    /// Builds a dev token (for tools and tests).
    pub fn token(sub: &str, email: &str, email_verified: bool, role: Option<&str>) -> String {
        let claims = serde_json::json!({
            "sub": sub, "email": email, "email_verified": email_verified, "role": role,
        });
        format!(
            "{DEV_TOKEN_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(claims.to_string())
        )
    }
}

#[async_trait]
impl TokenVerifier for DevTokenVerifier {
    async fn verify(&self, token: &str) -> Result<User, AuthError> {
        let payload = token
            .strip_prefix(DEV_TOKEN_PREFIX)
            .ok_or_else(|| AuthError::Invalid("not a dev token".to_owned()))?;
        let json = URL_SAFE_NO_PAD
            .decode(payload.trim_end_matches('='))
            .map_err(|_| AuthError::Invalid("dev token is not base64url".to_owned()))?;
        let claims: UserClaims = serde_json::from_slice(&json)
            .map_err(|_| AuthError::Invalid("dev token is not valid JSON claims".to_owned()))?;
        let mut user = claims.into_user()?;
        // Dev mode bypasses the second factor (local only): a dev token
        // without `amr` counts as a session that passed it.
        if user.amr.is_empty() {
            user.amr = vec!["dev".to_owned(), shared_entities::user::AMR_OTP.to_owned()];
        }
        Ok(user)
    }
}
