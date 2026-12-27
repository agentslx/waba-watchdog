//! HTTP routes of the `auth` Lambda. Handlers only translate HTTP <-> use
//! case input/output.
//!
//! | route                    | body            | does                                           |
//! |--------------------------|-----------------|------------------------------------------------|
//! | `POST /auth/request-code`| `{email,locale}`| 202, emails a code (same answer for any email) |
//! | `POST /auth/verify-code` | `{email,code}`  | 200 session + refresh cookie; user on first use|
//! | `POST /auth/refresh`     | -, cookie       | 200 session, rotated cookie (none in grace)    |
//! | `POST /auth/logout`      | -, cookie       | 204, ends this session, clears cookie          |
//! | `POST /auth/logout-all`  | -, cookie       | 204, ends every session of the user            |
//! | `GET /auth/oidc/{p}/start?return_to=` | - | 302 to the provider + state cookie   |
//! | `GET /auth/oidc/{p}/callback` | provider query | 302 to `return_to` + refresh cookie  |
//! | `POST /auth/mfa/verify`  | `{code}`, cookie| step 2 (TOTP/recovery code) -> 200 session     |
//! | `GET /auth/mfa/totp`     | -, bearer       | `{enabled, recovery_codes_left}`              |
//! | `POST /auth/mfa/totp/enroll` | -, bearer   | `{otpauth_uri, manual_key, expires_in}`       |
//! | `POST /auth/mfa/totp/confirm`| `{code}`, bearer | `{recovery_codes}`; TOTP on            |
//! | `POST /auth/mfa/recovery-codes` | `{code}`, bearer | new `{recovery_codes}`             |
//! | `POST /auth/mfa/totp/disable`| `{code}`, bearer | 204, TOTP off                          |
//!
//! Two-factor: when the user has TOTP, `verify-code` answers `{mfa_required:
//! true, expires_in}` and the OIDC callback redirects to `return_to` with
//! `auth_mfa=required`; both set the HttpOnly cookie `waba_mfa` (`Path=/auth/mfa`,
//! 5 min, the step-2 challenge). Bearer routes take our own access token
//! (`AuthUser`); code errors there are 422 `invalid_code` (not 401, which
//! means "token invalid" to clients).
//!
//! OIDC routes are top-level browser navigations: no CSRF header. The
//! callback is protected by `state` + the `waba_oidc` cookie (HttpOnly,
//! SameSite=Lax, `Path=/auth/oidc`, 10 min) set by start. Errors after a
//! valid start go back to `return_to` with `auth_error=<code>`
//! (`oidc_cancelled`, `oidc_unverified_email`, `disposable_email`,
//! `rate_limited`, `oidc_failed`). A `return_to` outside the app/admin
//! origins is refused (400 `invalid_return_url`, no redirect).
//!
//! CSRF: every POST route needs `X-Requested-With` (any value; forces a CORS
//! preflight cross-origin) and an `Origin` from the allow-list, else 403
//! `csrf_rejected`. The cookie is HttpOnly, Secure, SameSite (config),
//! `Path=/auth`.

use std::sync::Arc;

use axum::extract::FromRef;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;

use crate::domain::entities::oidc::{PENDING_LOGIN_TTL_SECS, with_error, with_param};
use crate::domain::repositories::{Ports, ProviderError};
use crate::domain::usecases::mfa::{self, MfaError, SignedIn};
use crate::domain::usecases::oidc_login::{self, Callback, FailReason, StartError};
use crate::domain::usecases::request_code::{RequestCodeError, request_code};
use crate::domain::usecases::sessions::{self, Session, SessionError};
use crate::domain::usecases::verify_code::{VerifyError, verify_code};
use crate::presentation::schemas::{
    CodeSent, EnrollmentBody, ErrorBody, MfaCode, MfaRequired, MfaStatusBody, OidcCallback,
    OidcStart, RecoveryCodesBody, RequestCode, SessionResponse, VerifyCode,
};

/// Header the app sends on every auth call (CSRF).
pub const CSRF_HEADER: &str = "x-requested-with";
pub const REFRESH_COOKIE: &str = "waba_refresh";
const COOKIE_PATH: &str = "/auth";
/// Binds a provider sign-in to the browser that started it.
pub const OIDC_STATE_COOKIE: &str = "waba_oidc";
const OIDC_COOKIE_PATH: &str = "/auth/oidc";
/// Step-2 challenge of a sign-in with TOTP.
pub const MFA_COOKIE: &str = "waba_mfa";
const MFA_COOKIE_PATH: &str = "/auth/mfa";
/// Query parameter on the OIDC return URL when step 2 is needed.
pub const MFA_PARAM: &str = "auth_mfa";

#[derive(Clone)]
pub struct AppState {
    pub ports: Ports,
    pub clock: SharedClock,
    pub allowed_origins: Arc<Vec<String>>,
    pub cookie_same_site: Arc<str>,
    /// Our own access tokens (two-factor settings routes).
    pub verifier: SharedVerifier,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(s: &AppState) -> Self {
        s.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/auth/request-code", post(post_request_code))
        .route("/auth/verify-code", post(post_verify_code))
        .route("/auth/refresh", post(post_refresh))
        .route("/auth/logout", post(post_logout))
        .route("/auth/logout-all", post(post_logout_all))
        .route("/auth/mfa/verify", post(post_mfa_verify))
        .route("/auth/mfa/totp", get(get_mfa_status))
        .route("/auth/mfa/totp/enroll", post(post_totp_enroll))
        .route("/auth/mfa/totp/confirm", post(post_totp_confirm))
        .route("/auth/mfa/totp/disable", post(post_totp_disable))
        .route("/auth/mfa/recovery-codes", post(post_recovery_codes))
        .route_layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
        // Browser navigations (after the CSRF layer, which they skip).
        .route("/auth/oidc/{provider}/start", get(get_oidc_start))
        .route("/auth/oidc/{provider}/callback", get(get_oidc_callback))
        .with_state(state)
}

fn error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "auth request failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

fn rate_limited(code: &'static str, retry_after: i64) -> Response {
    let mut res = error(StatusCode::TOO_MANY_REQUESTS, code);
    if let Ok(v) = HeaderValue::from_str(&retry_after.to_string()) {
        res.headers_mut().insert(header::RETRY_AFTER, v);
    }
    res
}

async fn csrf_guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let has_marker = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.trim().is_empty());
    let origin_ok = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|o| state.allowed_origins.iter().any(|a| a == o));
    if !(has_marker && origin_ok) {
        return error(StatusCode::FORBIDDEN, "csrf_rejected");
    }
    next.run(req).await
}

/// Client IP for the per-IP limits: `X-Edge-Client-Ip`, set by the edge
/// Worker from `CF-Connecting-IP` (a client-sent value is dropped there, and
/// Function URLs only accept the edge's signed calls). `X-Forwarded-For` is
/// never read: its first entry depends on the AWS front end. No header
/// (local server without the edge) = one shared `unknown` bucket.
fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-edge-client-ip")
        .and_then(|v| v.to_str().ok())
        .map(|ip| ip.trim().to_owned())
        .filter(|ip| !ip.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn refresh_cookie(headers: &HeaderMap) -> Option<String> {
    read_cookie(headers, REFRESH_COOKIE)
}

fn read_cookie(headers: &HeaderMap, cookie: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == cookie)
        .map(|(_, value)| value.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn cookie_header(state: &AppState, value: &str, max_age: i64) -> HeaderValue {
    let cookie = format!(
        "{REFRESH_COOKIE}={value}; Path={COOKIE_PATH}; Max-Age={max_age}; HttpOnly; Secure; SameSite={}",
        state.cookie_same_site
    );
    HeaderValue::from_str(&cookie).expect("cookie is ASCII")
}

fn with_cookie(mut res: Response, cookie: HeaderValue) -> Response {
    res.headers_mut().insert(header::SET_COOKIE, cookie);
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn session_response(state: &AppState, session: &Session, new_user: bool) -> Response {
    let mut res = Json(SessionResponse::new(session, new_user)).into_response();
    match &session.refresh_token {
        Some(token) => with_cookie(res, cookie_header(state, token, session.refresh_expires_in)),
        // Grace refresh: the browser keeps the cookie another tab just got.
        None => {
            res.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            res
        }
    }
}

fn cleared(state: &AppState, res: Response) -> Response {
    with_cookie(res, cookie_header(state, "", 0))
}

fn mfa_cookie(state: &AppState, value: &str, max_age: i64) -> HeaderValue {
    let cookie = format!(
        "{MFA_COOKIE}={value}; Path={MFA_COOKIE_PATH}; Max-Age={max_age}; HttpOnly; Secure; SameSite={}",
        state.cookie_same_site
    );
    HeaderValue::from_str(&cookie).expect("cookie is ASCII")
}

fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

fn append_cookie(mut res: Response, cookie: HeaderValue) -> Response {
    res.headers_mut().append(header::SET_COOKIE, cookie);
    res
}

/// Session or step-2 answer of a passed first factor (`verify-code`).
fn signed_in_response(state: &AppState, outcome: &SignedIn, new_user: bool) -> Response {
    match outcome {
        SignedIn::Session(session) => session_response(state, session, new_user),
        SignedIn::MfaRequired { token, expires_in } => {
            let res = Json(MfaRequired {
                mfa_required: true,
                expires_in: *expires_in,
            })
            .into_response();
            with_cookie(res, mfa_cookie(state, token, *expires_in))
        }
    }
}

fn body<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
    payload
        .map(|Json(t)| t)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_body"))
}

async fn post_request_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<RequestCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let locale = req.locale.as_deref().unwrap_or("en");
    let now = state.clock.now();
    match request_code(&state.ports, &req.email, locale, &client_ip(&headers), now).await {
        Ok(()) => (
            StatusCode::ACCEPTED,
            Json(CodeSent {
                status: "code_sent",
            }),
        )
            .into_response(),
        Err(RequestCodeError::InvalidEmail) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_email")
        }
        Err(RequestCodeError::DisposableEmail) => error(StatusCode::FORBIDDEN, "disposable_email"),
        Err(RequestCodeError::RateLimited { retry_after }) => {
            rate_limited("rate_limited", retry_after)
        }
        Err(RequestCodeError::Delivery(e)) => {
            tracing::error!(error = %e, "login code email not sent");
            error(StatusCode::SERVICE_UNAVAILABLE, "email_unavailable")
        }
        Err(RequestCodeError::Storage(e)) => internal(e),
    }
}

async fn post_verify_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<VerifyCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let now = state.clock.now();
    match verify_code(
        &state.ports,
        &req.email,
        &req.code,
        &client_ip(&headers),
        now,
    )
    .await
    {
        Ok(v) => signed_in_response(&state, &v.outcome, v.new_user),
        Err(VerifyError::InvalidEmail) => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_email"),
        Err(VerifyError::InvalidCode) => error(StatusCode::UNAUTHORIZED, "invalid_code"),
        Err(VerifyError::CodeExpired) => error(StatusCode::UNAUTHORIZED, "code_expired"),
        Err(VerifyError::TooManyAttempts) => {
            error(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts")
        }
        Err(VerifyError::RateLimited { retry_after }) => rate_limited("rate_limited", retry_after),
        Err(VerifyError::Signing(e)) => internal(e),
        Err(VerifyError::Storage(e)) => internal(e),
    }
}

fn session_error(state: &AppState, e: SessionError) -> Response {
    match e {
        SessionError::Expired => cleared(state, error(StatusCode::UNAUTHORIZED, "session_expired")),
        SessionError::Signing(e) => internal(e),
        SessionError::Storage(e) => internal(e),
    }
}

async fn post_refresh(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = refresh_cookie(&headers) else {
        return session_error(&state, SessionError::Expired);
    };
    match sessions::refresh(&state.ports, &token, state.clock.now()).await {
        Ok(session) => session_response(&state, &session, false),
        Err(e) => session_error(&state, e),
    }
}

async fn post_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = refresh_cookie(&headers)
        && let Err(e) = sessions::logout(&state.ports, &token, state.clock.now()).await
    {
        return session_error(&state, e);
    }
    cleared(&state, StatusCode::NO_CONTENT.into_response())
}

async fn post_logout_all(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = refresh_cookie(&headers) else {
        return session_error(&state, SessionError::Expired);
    };
    match sessions::logout_all(&state.ports, &token, state.clock.now()).await {
        Ok(()) => cleared(&state, StatusCode::NO_CONTENT.into_response()),
        Err(e) => session_error(&state, e),
    }
}

fn oidc_cookie(value: &str, max_age: i64) -> HeaderValue {
    // Lax: the callback is a cross-site top-level GET from the provider.
    let cookie = format!(
        "{OIDC_STATE_COOKIE}={value}; Path={OIDC_COOKIE_PATH}; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax"
    );
    HeaderValue::from_str(&cookie).expect("cookie is ASCII")
}

/// 302 to `location` with these cookies; never cached, no referrer leak.
fn redirect(location: &str, cookies: Vec<HeaderValue>) -> Response {
    let Ok(location) = HeaderValue::from_str(location) else {
        return error(StatusCode::BAD_REQUEST, "invalid_return_url");
    };
    let mut res = StatusCode::FOUND.into_response();
    let h = res.headers_mut();
    h.insert(header::LOCATION, location);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    for c in cookies {
        h.append(header::SET_COOKIE, c);
    }
    res
}

async fn get_oidc_start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<OidcStart>,
) -> Response {
    let return_to = q.return_to.unwrap_or_default();
    let now = state.clock.now();
    let started = oidc_login::start(
        &state.ports,
        &provider,
        &return_to,
        &state.allowed_origins,
        &client_ip(&headers),
        now,
    )
    .await;
    match started {
        Ok(s) => redirect(&s.url, vec![oidc_cookie(&s.state, PENDING_LOGIN_TTL_SECS)]),
        Err(StartError::UnknownProvider) => error(StatusCode::NOT_FOUND, "unknown_provider"),
        Err(StartError::InvalidReturnUrl) => error(StatusCode::BAD_REQUEST, "invalid_return_url"),
        Err(StartError::RateLimited { .. }) => {
            redirect(&with_error(&return_to, "rate_limited"), vec![])
        }
        Err(e) => {
            tracing::error!(error = %e, provider, "OIDC start failed");
            redirect(&with_error(&return_to, "oidc_failed"), vec![])
        }
    }
}

fn fail_code(provider: &str, reason: &FailReason) -> &'static str {
    match reason {
        FailReason::Cancelled => "oidc_cancelled",
        FailReason::UnverifiedEmail => "oidc_unverified_email",
        FailReason::DisposableEmail => "disposable_email",
        FailReason::InvalidState | FailReason::Provider(ProviderError::Rejected(_)) => {
            tracing::warn!(error = %reason, provider, "OIDC sign-in rejected");
            "oidc_failed"
        }
        FailReason::Provider(ProviderError::Unavailable(_))
        | FailReason::Signing(_)
        | FailReason::Storage(_) => {
            tracing::error!(error = %reason, provider, "OIDC sign-in failed");
            "oidc_failed"
        }
    }
}

async fn get_oidc_callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<OidcCallback>,
) -> Response {
    let cookie_state = read_cookie(&headers, OIDC_STATE_COOKIE);
    let callback = Callback {
        state: q.state.as_deref(),
        code: q.code.as_deref(),
        error: q.error.as_deref(),
        cookie_state: cookie_state.as_deref(),
    };
    let clear = oidc_cookie("", 0);
    match oidc_login::finish(&state.ports, &provider, callback, state.clock.now()).await {
        Ok(f) => match &f.outcome {
            SignedIn::Session(session) => {
                // A sign-in always issues a refresh token.
                let session = cookie_header(
                    &state,
                    session.refresh_token.as_deref().unwrap_or_default(),
                    session.refresh_expires_in,
                );
                redirect(&f.return_to, vec![session, clear])
            }
            SignedIn::MfaRequired { token, expires_in } => redirect(
                &with_param(&f.return_to, MFA_PARAM, "required"),
                vec![mfa_cookie(&state, token, *expires_in), clear],
            ),
        },
        Err(failed) => {
            let code = fail_code(&provider, &failed.reason);
            let back = failed.return_to.unwrap_or_else(|| {
                let origin = state.allowed_origins.first().map(String::as_str);
                format!("{}/", origin.unwrap_or(""))
            });
            redirect(&with_error(&back, code), vec![clear])
        }
    }
}

fn mfa_error(e: MfaError) -> Response {
    match e {
        MfaError::InvalidCode => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_code"),
        MfaError::ChallengeExpired => error(StatusCode::UNAUTHORIZED, "mfa_expired"),
        MfaError::TooManyAttempts => error(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts"),
        MfaError::RateLimited { retry_after } => rate_limited("rate_limited", retry_after),
        MfaError::AlreadyEnabled => error(StatusCode::CONFLICT, "mfa_already_enabled"),
        MfaError::NotEnabled => error(StatusCode::CONFLICT, "mfa_not_enabled"),
        MfaError::EnrollmentExpired => error(StatusCode::CONFLICT, "mfa_enrollment_expired"),
        MfaError::Signing(e) => internal(e),
        MfaError::Storage(e) => internal(e),
    }
}

/// Step 2 of a sign-in. The challenge comes from the `waba_mfa` cookie.
async fn post_mfa_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<MfaCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let clear = mfa_cookie(&state, "", 0);
    let Some(token) = read_cookie(&headers, MFA_COOKIE) else {
        return append_cookie(mfa_error(MfaError::ChallengeExpired), clear);
    };
    let now = state.clock.now();
    match mfa::verify_challenge(&state.ports, &token, &req.code, &client_ip(&headers), now).await {
        Ok(session) => append_cookie(session_response(&state, &session, false), clear),
        // Same answer as verify-code for a wrong code.
        Err(MfaError::InvalidCode) => error(StatusCode::UNAUTHORIZED, "invalid_code"),
        Err(e @ (MfaError::ChallengeExpired | MfaError::TooManyAttempts)) => {
            append_cookie(mfa_error(e), clear)
        }
        Err(e) => mfa_error(e),
    }
}

async fn get_mfa_status(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match mfa::status(&state.ports, user.id.as_str()).await {
        Ok(s) => no_store(
            Json(MfaStatusBody {
                enabled: s.enabled,
                recovery_codes_left: s.recovery_codes_left,
            })
            .into_response(),
        ),
        Err(e) => mfa_error(e),
    }
}

async fn post_totp_enroll(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let now = state.clock.now();
    match mfa::start_enrollment(&state.ports, user.id.as_str(), &user.email, now).await {
        Ok(e) => no_store(
            Json(EnrollmentBody {
                otpauth_uri: e.otpauth_uri,
                manual_key: e.manual_key,
                expires_in: e.expires_in,
            })
            .into_response(),
        ),
        Err(e) => mfa_error(e),
    }
}

async fn post_totp_confirm(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    payload: Result<Json<MfaCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let now = state.clock.now();
    let confirmed = mfa::confirm_enrollment(
        &state.ports,
        user.id.as_str(),
        user.session_id.as_deref(),
        &req.code,
        &client_ip(&headers),
        now,
    )
    .await;
    match confirmed {
        Ok(recovery_codes) => no_store(Json(RecoveryCodesBody { recovery_codes }).into_response()),
        Err(e) => mfa_error(e),
    }
}

async fn post_recovery_codes(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    payload: Result<Json<MfaCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let now = state.clock.now();
    let ip = client_ip(&headers);
    match mfa::regenerate_recovery_codes(&state.ports, user.id.as_str(), &req.code, &ip, now).await
    {
        Ok(recovery_codes) => no_store(Json(RecoveryCodesBody { recovery_codes }).into_response()),
        Err(e) => mfa_error(e),
    }
}

async fn post_totp_disable(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    payload: Result<Json<MfaCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let now = state.clock.now();
    let ip = client_ip(&headers);
    match mfa::disable(&state.ports, user.id.as_str(), &req.code, &ip, now).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => mfa_error(e),
    }
}
