//! User authentication: turns a bearer session token into a verified
//! [`User`] (design.md section 2, Auth).
//!
//! - [`TokenVerifier`]: the port. Impls (cargo features): `jwt`
//!   ([`jwt::JwtVerifier`], our own EdDSA access tokens issued by the `auth`
//!   feature; also [`jwt::AccessTokenSigner`] for that feature), `dev`
//!   ([`dev::DevTokenVerifier`], local only, no keys), `testing`
//!   ([`testing::FakeTokenVerifier`], fixed token map for Seam-1 tests).
//! - [`AuthUser`]: axum extractor. Put a [`SharedVerifier`] in the router
//!   state (`FromRef`) and take `AuthUser(user): AuthUser` in a handler. A
//!   request without a valid `Authorization: Bearer <token>` gets 401
//!   `{"code":"unauthorized"}` before the handler runs.
//! - [`AdminUser`]: same, plus 403 `{"code":"forbidden"}` unless the user has
//!   the `admin` platform role, and 403 `mfa_enrollment_required` (no TOTP
//!   set up) / `mfa_required` (this session did not pass it) unless the
//!   token's `amr` has `otp` (a second factor). Dev tokens bypass it.
//! - [`from_env`]: picks the impl from `AUTH_MODE` (`jwt` default, `dev`).

mod claims;
#[cfg(feature = "dev")]
pub mod dev;
#[cfg(feature = "jwt")]
pub mod jwt;
#[cfg(feature = "testing")]
pub mod testing;

use std::sync::Arc;

use async_trait::async_trait;
use axum::Json;
use axum::extract::{FromRef, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

pub use shared_entities::{User, UserId};

/// Why a token was not accepted. Reasons never contain the token.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AuthError {
    #[error("no bearer token")]
    Missing,
    #[error("invalid token: {0}")]
    Invalid(String),
    /// The verifier could not check the token (e.g. key store unreachable).
    #[error("token verification unavailable: {0}")]
    Unavailable(String),
}

/// Verifies a session token and returns the user it belongs to.
#[async_trait]
pub trait TokenVerifier: Send + Sync {
    async fn verify(&self, token: &str) -> Result<User, AuthError>;
}

/// What router state holds (via `FromRef`) for the extractors.
pub type SharedVerifier = Arc<dyn TokenVerifier>;

/// Authenticated user of the request. See the module docs.
#[derive(Debug, Clone)]
pub struct AuthUser(pub User);

/// Authenticated user with the `admin` platform role and a second factor
/// passed in this session.
#[derive(Debug, Clone)]
pub struct AdminUser(pub User);

/// Rejection of [`AuthUser`] / [`AdminUser`]: JSON `{"code": ..}` with a
/// stable code the frontend can translate.
#[derive(Debug)]
pub enum AuthRejection {
    Unauthorized,
    Forbidden,
    /// Admin without a second factor enrolled.
    MfaEnrollmentRequired,
    /// Admin with a second factor, but this session did not pass it.
    MfaRequired,
    Unavailable,
}

impl IntoResponse for AuthRejection {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            AuthRejection::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AuthRejection::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            AuthRejection::MfaEnrollmentRequired => {
                (StatusCode::FORBIDDEN, "mfa_enrollment_required")
            }
            AuthRejection::MfaRequired => (StatusCode::FORBIDDEN, "mfa_required"),
            AuthRejection::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "auth_unavailable"),
        };
        let body = Json(serde_json::json!({ "code": code }));
        if status == StatusCode::UNAUTHORIZED {
            (status, [(header::WWW_AUTHENTICATE, "Bearer")], body).into_response()
        } else {
            (status, body).into_response()
        }
    }
}

/// Header the edge Worker (`edge/`) moves the client's `Authorization` to,
/// because SigV4 for the Function URL takes `Authorization`. The Worker
/// drops a client-sent copy, and Function URLs only accept signed calls.
pub const CLIENT_AUTHORIZATION: &str = "x-client-authorization";

fn bearer(parts: &Parts) -> Option<&str> {
    bearer_token(&parts.headers)
}

/// Bearer token from `X-Client-Authorization` (behind the edge) or else
/// `Authorization` (direct, local), if well formed (scheme
/// case-insensitive). The same rule the extractors use, for a feature that
/// forwards the caller's token.
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers
        .get(CLIENT_AUTHORIZATION)
        .or_else(|| headers.get(header::AUTHORIZATION))?
        .to_str()
        .ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync,
    SharedVerifier: FromRef<S>,
{
    type Rejection = AuthRejection;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Some(token) = bearer(parts) else {
            return Err(AuthRejection::Unauthorized);
        };
        let verifier = SharedVerifier::from_ref(state);
        match verifier.verify(token).await {
            Ok(user) => Ok(AuthUser(user)),
            Err(AuthError::Unavailable(reason)) => {
                tracing::error!(%reason, "token verification unavailable");
                Err(AuthRejection::Unavailable)
            }
            Err(err) => {
                tracing::info!(reason = %err, "rejected session token");
                Err(AuthRejection::Unauthorized)
            }
        }
    }
}

impl<S> FromRequestParts<S> for AdminUser
where
    S: Send + Sync,
    SharedVerifier: FromRef<S>,
{
    type Rejection = AuthRejection;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        if !user.is_admin() {
            Err(AuthRejection::Forbidden)
        } else if user.has_mfa() {
            Ok(AdminUser(user))
        } else if user.mfa_enrolled {
            Err(AuthRejection::MfaRequired)
        } else {
            Err(AuthRejection::MfaEnrollmentRequired)
        }
    }
}

/// `APP_ENV` values that mean production. Dev auth is refused there.
const PROD_ENVS: &[&str] = &["prod", "production"];

/// Whether dev auth may run. Refused when `app_env` is a production value or
/// the process runs on AWS Lambda (`AWS_EXECUTION_ENV`), whatever `AUTH_MODE` says.
pub fn dev_mode_allowed(app_env: Option<&str>, on_aws: bool) -> Result<(), String> {
    if let Some(env) = app_env
        && PROD_ENVS.contains(&env.trim().to_ascii_lowercase().as_str())
    {
        return Err(format!("AUTH_MODE=dev is refused when APP_ENV={env}"));
    }
    if on_aws {
        return Err("AUTH_MODE=dev is refused on AWS Lambda".to_owned());
    }
    Ok(())
}

/// Builds the verifier from env:
/// - `AUTH_MODE=jwt` (default): `AUTH_ISSUER`, `AUTH_AUDIENCE` and the secret
///   `auth_verification_keys` (see [`jwt`]). Needs feature `jwt`.
/// - `AUTH_MODE=dev`: [`dev::DevTokenVerifier`]; refused when `APP_ENV=prod`
///   or on AWS Lambda. Needs feature `dev`.
pub async fn from_env() -> Result<SharedVerifier, String> {
    let mode = std::env::var("AUTH_MODE").unwrap_or_else(|_| "jwt".to_owned());
    match mode.as_str() {
        #[cfg(feature = "dev")]
        "dev" => {
            let app_env = std::env::var("APP_ENV").ok();
            dev_mode_allowed(
                app_env.as_deref(),
                std::env::var_os("AWS_EXECUTION_ENV").is_some(),
            )?;
            tracing::warn!("AUTH_MODE=dev: accepting unsigned dev tokens (local only)");
            Ok(Arc::new(dev::DevTokenVerifier))
        }
        #[cfg(feature = "jwt")]
        "jwt" => Ok(Arc::new(jwt::JwtVerifier::new(
            jwt::JwtConfig::from_env().await?,
            Arc::new(infra_clock::SystemClock),
        ))),
        other => Err(format!(
            "AUTH_MODE={other} is not supported by this build (features: jwt, dev)"
        )),
    }
}
