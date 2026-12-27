//! HTTP routes of the `auth` Lambda. Handlers only translate HTTP <-> use
//! case input/output. Cookies and the CSRF guard: `cookies.rs`.
//!
//! | route                    | body            | does                                           |
//! |--------------------------|-----------------|------------------------------------------------|
//! | `POST /auth/request-code`| `{email,locale}`| 202, emails a code (same answer for any email) + `saas_template_login` |
//! | `POST /auth/verify-code` | `{email,code}`, `saas_template_login` | 200 session + refresh cookie + `saas_template_device`; user on first use |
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
//! Email code: the code only works in the browser that asked for it (the
//! `saas_template_login` cookie of `request-code`); without it `verify-code` answers
//! 401 `code_expired` and counts nothing. A passed code sets `saas_template_device`
//! (Known Device of that email: its own `request-code` budget).
//!
//! Two-factor: when the user has TOTP, `verify-code` answers `{mfa_required:
//! true, expires_in}` and the OIDC callback redirects to `return_to` with
//! `auth_mfa=required`; both set the HttpOnly cookie `saas_template_mfa` (`Path=/auth/mfa`,
//! 5 min, the step-2 challenge). Bearer routes take our own access token
//! (`AuthUser`); code errors there are 422 `invalid_code` (not 401, which
//! means "token invalid" to clients).
//!
//! OIDC routes are top-level browser navigations: no CSRF header. The
//! callback is protected by `state` + the `saas_template_oidc` cookie (HttpOnly,
//! SameSite=Lax, `Path=/auth/oidc`, 10 min) set by start. Errors after a
//! valid start go back to `return_to` with `auth_error=<code>`
//! (`oidc_cancelled`, `oidc_unverified_email`, `disposable_email`,
//! `rate_limited`, `oidc_failed`). A `return_to` outside the app/admin
//! origins is refused (400 `invalid_return_url`, no redirect).
//!
//! CSRF: every POST route needs `X-Requested-With` (any value; forces a CORS
//! preflight cross-origin) and an `Origin` from the allow-list, else 403
//! `csrf_rejected`. Cookies are HttpOnly, Secure, SameSite (config; OIDC
//! state always Lax).

use std::sync::Arc;

use axum::extract::FromRef;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body as body};

use crate::domain::entities::oidc::{PENDING_LOGIN_TTL_SECS, with_error, with_param};
use crate::domain::repositories::{MailError, Ports, ProviderError};
use crate::domain::usecases::mfa::{self, MfaError, SignedIn};
use crate::domain::usecases::oidc_login::{self, Callback, FailReason, StartError};
use crate::domain::usecases::request_code::{CodeRequest, RequestCodeError, request_code};
use crate::domain::usecases::sessions::{self, Session, SessionError};
use crate::domain::usecases::verify_code::{CodeEntry, VerifyError, verify_code};
use crate::presentation::cookies::{
    self, CookieSpec, DEVICE, DEVICE_MAX_AGE, LOGIN, MFA, OIDC, REFRESH, client_ip, csrf_guard,
    read_cookie,
};
use crate::presentation::schemas::{
    CodeSent, EnrollmentBody, MfaCode, MfaRequired, MfaStatusBody, OidcCallback, OidcStart,
    RecoveryCodesBody, RequestCode, SessionResponse, VerifyCode,
};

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

impl AppState {
    /// A first-party cookie (SameSite from config).
    fn cookie(&self, spec: CookieSpec, value: &str, max_age: i64) -> HeaderValue {
        cookies::cookie(spec, value, max_age, &self.cookie_same_site)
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

fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Adds `Set-Cookie` headers; answers that set cookies are never cached.
fn with_cookies(res: Response, cookies: impl IntoIterator<Item = HeaderValue>) -> Response {
    let mut res = no_store(res);
    for c in cookies {
        res.headers_mut().append(header::SET_COOKIE, c);
    }
    res
}

fn refresh_cookie(state: &AppState, session: &Session) -> Option<HeaderValue> {
    // `None`: grace refresh; the browser keeps the cookie another tab just got.
    session
        .refresh_token
        .as_deref()
        .map(|t| state.cookie(REFRESH, t, session.refresh_expires_in))
}

fn session_response(state: &AppState, session: &Session, new_user: bool) -> Response {
    let res = Json(SessionResponse::new(session, new_user)).into_response();
    with_cookies(res, refresh_cookie(state, session))
}

fn cleared(state: &AppState, res: Response) -> Response {
    with_cookies(res, [state.cookie(REFRESH, "", 0)])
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
            with_cookies(res, [state.cookie(MFA, token, *expires_in)])
        }
    }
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
    let device = read_cookie(&headers, DEVICE);
    let ip = client_ip(&headers);
    let request = CodeRequest {
        email: &req.email,
        locale: req.locale.as_deref().unwrap_or("en"),
        ip: &ip,
        device: device.as_deref(),
    };
    match request_code(&state.ports, request, state.clock.now()).await {
        Ok(sent) => {
            let res = (
                StatusCode::ACCEPTED,
                Json(CodeSent {
                    status: "code_sent",
                }),
            )
                .into_response();
            with_cookies(res, [state.cookie(LOGIN, &sent.attempt, sent.expires_in)])
        }
        Err(RequestCodeError::InvalidEmail) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_email")
        }
        Err(RequestCodeError::DisposableEmail) => error(StatusCode::FORBIDDEN, "disposable_email"),
        Err(RequestCodeError::RateLimited { retry_after }) => {
            rate_limited("rate_limited", retry_after)
        }
        Err(RequestCodeError::Delivery(e)) => {
            match &e {
                MailError::Retryable(_) => tracing::warn!(error = %e, "login code email not sent"),
                MailError::Permanent(_) => tracing::error!(error = %e, "login code email refused"),
            }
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
    let attempt = read_cookie(&headers, LOGIN);
    let ip = client_ip(&headers);
    let entry = CodeEntry {
        email: &req.email,
        code: &req.code,
        attempt: attempt.as_deref(),
        ip: &ip,
    };
    match verify_code(&state.ports, entry, state.clock.now()).await {
        Ok(v) => {
            let res = signed_in_response(&state, &v.outcome, v.new_user);
            with_cookies(
                res,
                [
                    state.cookie(LOGIN, "", 0),
                    state.cookie(DEVICE, &v.device, DEVICE_MAX_AGE),
                ],
            )
        }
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
    let Some(token) = read_cookie(&headers, REFRESH) else {
        return session_error(&state, SessionError::Expired);
    };
    match sessions::refresh(&state.ports, &token, state.clock.now()).await {
        Ok(session) => session_response(&state, &session, false),
        Err(e) => session_error(&state, e),
    }
}

async fn post_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = read_cookie(&headers, REFRESH)
        && let Err(e) = sessions::logout(&state.ports, &token, state.clock.now()).await
    {
        return session_error(&state, e);
    }
    cleared(&state, StatusCode::NO_CONTENT.into_response())
}

async fn post_logout_all(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = read_cookie(&headers, REFRESH) else {
        return session_error(&state, SessionError::Expired);
    };
    match sessions::logout_all(&state.ports, &token, state.clock.now()).await {
        Ok(()) => cleared(&state, StatusCode::NO_CONTENT.into_response()),
        Err(e) => session_error(&state, e),
    }
}

/// Lax: the callback is a cross-site top-level GET from the provider.
fn oidc_cookie(value: &str, max_age: i64) -> HeaderValue {
    cookies::cookie(OIDC, value, max_age, "Lax")
}

/// 302 to `location` with these cookies; never cached, no referrer leak.
fn redirect(location: &str, cookies: Vec<HeaderValue>) -> Response {
    let Ok(location) = HeaderValue::from_str(location) else {
        return error(StatusCode::BAD_REQUEST, "invalid_return_url");
    };
    let mut res = StatusCode::FOUND.into_response();
    let h = res.headers_mut();
    h.insert(header::LOCATION, location);
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    with_cookies(res, cookies)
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
    let cookie_state = read_cookie(&headers, OIDC);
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
                let session = state.cookie(
                    REFRESH,
                    session.refresh_token.as_deref().unwrap_or_default(),
                    session.refresh_expires_in,
                );
                redirect(&f.return_to, vec![session, clear])
            }
            SignedIn::MfaRequired { token, expires_in } => redirect(
                &with_param(&f.return_to, MFA_PARAM, "required"),
                vec![state.cookie(MFA, token, *expires_in), clear],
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
        MfaError::Otp(e) => internal(e),
        MfaError::Storage(e) => internal(e),
    }
}

/// Step 2 of a sign-in. The challenge comes from the `saas_template_mfa` cookie.
async fn post_mfa_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<MfaCode>, JsonRejection>,
) -> Response {
    let req = match body(payload) {
        Ok(r) => r,
        Err(res) => return res,
    };
    let clear = state.cookie(MFA, "", 0);
    let Some(token) = read_cookie(&headers, MFA) else {
        return with_cookies(mfa_error(MfaError::ChallengeExpired), [clear]);
    };
    let now = state.clock.now();
    match mfa::verify_challenge(&state.ports, &token, &req.code, &client_ip(&headers), now).await {
        Ok(session) => with_cookies(session_response(&state, &session, false), [clear]),
        // Same answer as verify-code for a wrong code.
        Err(MfaError::InvalidCode) => error(StatusCode::UNAUTHORIZED, "invalid_code"),
        Err(e @ (MfaError::ChallengeExpired | MfaError::TooManyAttempts)) => {
            with_cookies(mfa_error(e), [clear])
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
