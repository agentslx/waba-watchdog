//! HTTP routes of the `auth` Lambda. Handlers only translate HTTP <-> use
//! case input/output.
//!
//! | route                    | body            | does                                           |
//! |--------------------------|-----------------|------------------------------------------------|
//! | `POST /auth/request-code`| `{email,locale}`| 202, emails a code (same answer for any email) |
//! | `POST /auth/verify-code` | `{email,code}`  | 200 session + refresh cookie; user on first use|
//! | `POST /auth/refresh`     | -, cookie       | 200 session, rotated cookie                    |
//! | `POST /auth/logout`      | -, cookie       | 204, ends this session, clears cookie          |
//! | `POST /auth/logout-all`  | -, cookie       | 204, ends every session of the user            |
//!
//! CSRF: every route needs `X-Requested-With` (any value; forces a CORS
//! preflight cross-origin) and an `Origin` from the allow-list, else 403
//! `csrf_rejected`. The cookie is HttpOnly, Secure, SameSite (config),
//! `Path=/auth`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use infra_clock::SharedClock;

use crate::domain::repositories::Ports;
use crate::domain::usecases::request_code::{RequestCodeError, request_code};
use crate::domain::usecases::sessions::{self, Session, SessionError};
use crate::domain::usecases::verify_code::{VerifyError, verify_code};
use crate::presentation::schemas::{CodeSent, ErrorBody, RequestCode, SessionResponse, VerifyCode};

/// Header the app sends on every auth call (CSRF).
pub const CSRF_HEADER: &str = "x-requested-with";
pub const REFRESH_COOKIE: &str = "waba_refresh";
const COOKIE_PATH: &str = "/auth";

#[derive(Clone)]
pub struct AppState {
    pub ports: Ports,
    pub clock: SharedClock,
    pub allowed_origins: Arc<Vec<String>>,
    pub cookie_same_site: Arc<str>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/auth/request-code", post(post_request_code))
        .route("/auth/verify-code", post(post_verify_code))
        .route("/auth/refresh", post(post_refresh))
        .route("/auth/logout", post(post_logout))
        .route("/auth/logout-all", post(post_logout_all))
        .route_layer(middleware::from_fn_with_state(state.clone(), csrf_guard))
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

/// First `X-Forwarded-For` entry (the edge sets it to the client IP;
/// Function URLs only accept the edge's signed calls).
fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|ip| ip.trim().to_owned())
        .filter(|ip| !ip.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn refresh_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == REFRESH_COOKIE)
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
    let res = Json(SessionResponse::new(session, new_user)).into_response();
    with_cookie(
        res,
        cookie_header(state, &session.refresh_token, session.refresh_expires_in),
    )
}

fn cleared(state: &AppState, res: Response) -> Response {
    with_cookie(res, cookie_header(state, "", 0))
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
        Ok(v) => session_response(&state, &v.session, v.new_user),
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
