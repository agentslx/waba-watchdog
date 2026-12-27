//! Every cookie of the `auth` API, built by one function (always HttpOnly
//! and Secure), plus the request guards (CSRF, client IP).
//!
//! | cookie         | path                | life      | holds                                  |
//! |----------------|---------------------|-----------|----------------------------------------|
//! | `saas_template_refresh` | `/auth`             | session   | refresh token (rotated on every use)   |
//! | `saas_template_login`   | `/auth/verify-code` | 10 min    | Login Attempt of the last code request |
//! | `saas_template_device`  | `/auth/request-code`| 1 year    | Known Device token of one email        |
//! | `saas_template_mfa`     | `/auth/mfa`         | 5 min     | step-2 challenge                       |
//! | `saas_template_oidc`    | `/auth/oidc`        | 10 min    | OIDC `state` (always `SameSite=Lax`)   |

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use infra_runtime::http::error_response;

use crate::presentation::lambda_handler::AppState;

/// Header the app sends on every auth call (CSRF).
pub const CSRF_HEADER: &str = "x-requested-with";

/// One cookie kind: name and path.
#[derive(Clone, Copy)]
pub struct CookieSpec {
    pub name: &'static str,
    pub path: &'static str,
}

pub const REFRESH: CookieSpec = CookieSpec {
    name: "saas_template_refresh",
    path: "/auth",
};
/// Binds a code request to the browser that made it (BS-01).
pub const LOGIN: CookieSpec = CookieSpec {
    name: "saas_template_login",
    path: "/auth/verify-code",
};
/// The browser signed in with this email before (own code budget).
pub const DEVICE: CookieSpec = CookieSpec {
    name: "saas_template_device",
    path: "/auth/request-code",
};
/// Step-2 challenge of a sign-in with TOTP.
pub const MFA: CookieSpec = CookieSpec {
    name: "saas_template_mfa",
    path: "/auth/mfa",
};
/// Binds a provider sign-in to the browser that started it.
pub const OIDC: CookieSpec = CookieSpec {
    name: "saas_template_oidc",
    path: "/auth/oidc",
};

/// Known Device cookie lifetime (renewed at each code sign-in).
pub const DEVICE_MAX_AGE: i64 = 365 * 86_400;

/// `Set-Cookie` value. `max_age` 0 clears the cookie. `same_site`:
/// `Strict` | `Lax` | `None` (from config, or `Lax` for OIDC).
pub fn cookie(spec: CookieSpec, value: &str, max_age: i64, same_site: &str) -> HeaderValue {
    let cookie = format!(
        "{}={value}; Path={}; Max-Age={max_age}; HttpOnly; Secure; SameSite={same_site}",
        spec.name, spec.path
    );
    // Values are our own base64url / hex tokens.
    HeaderValue::from_str(&cookie).expect("cookie is ASCII")
}

/// The cookie with this name from the request, if not empty.
pub fn read_cookie(headers: &HeaderMap, spec: CookieSpec) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == spec.name)
        .map(|(_, value)| value.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Every POST route needs `X-Requested-With` and an allow-listed `Origin`.
pub async fn csrf_guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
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
        return error_response(StatusCode::FORBIDDEN, "csrf_rejected");
    }
    next.run(req).await
}

/// Client IP for the per-IP limits: `X-Edge-Client-Ip`, set by the edge
/// Worker from `CF-Connecting-IP` (a client-sent value is dropped there, and
/// Function URLs only accept the edge's signed calls). `X-Forwarded-For` is
/// never read: its first entry depends on the AWS front end. No header
/// (local server without the edge) = one shared `unknown` bucket.
pub fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-edge-client-ip")
        .and_then(|v| v.to_str().ok())
        .map(|ip| ip.trim().to_owned())
        .filter(|ip| !ip.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}
