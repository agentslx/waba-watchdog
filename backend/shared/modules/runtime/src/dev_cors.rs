//! Dev-only CORS for the local server. In AWS only the edge Worker sets CORS
//! headers (`edge/src/cors.ts`); Lambdas never do. Locally the app/admin may
//! call a feature's axum server directly, so [`App::run`](crate::App::run)
//! adds this layer when `DEV_CORS_ORIGINS` is set (the `make dev*` targets
//! set it). Same rules as the edge: exact origins, credentials allowed.
//!
//! `DEV_CORS_ORIGINS` is refused (startup error) with `APP_ENV=prod` or on
//! Lambda. Every origin must be `http(s)://host[:port]`; one invalid entry
//! fails the start (nothing is silently dropped).

use std::time::Duration;

use axum::http::{HeaderName, HeaderValue, Method, Uri, header};
use tower_http::cors::{AllowOrigin, CorsLayer};

/// Comma separated origins, e.g. `http://localhost:3000,http://localhost:5173`.
pub const DEV_CORS_ENV: &str = "DEV_CORS_ORIGINS";

/// Exact origins from a comma separated list. A trailing `/` is dropped;
/// anything else that is not `http(s)://host[:port]` (paths, queries, `*`,
/// other schemes) is an error.
pub fn parse_origins(value: &str) -> Result<Vec<HeaderValue>, String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .map(|raw| {
            let origin = raw.trim_end_matches('/');
            let bad =
                || format!("{DEV_CORS_ENV}: invalid origin {raw:?} (use http(s)://host[:port])");
            let uri: Uri = origin.parse().map_err(|_| bad())?;
            let scheme_ok = matches!(uri.scheme_str(), Some("http" | "https"));
            let host_ok = uri.authority().is_some_and(|a| !a.host().is_empty());
            let bare = origin.matches('/').count() == 2 && uri.query().is_none();
            if !(scheme_ok && host_ok && bare) || origin.contains('@') {
                return Err(bad());
            }
            HeaderValue::from_str(origin).map_err(|_| bad())
        })
        .collect()
}

/// The layer for `origins` (methods and headers as the edge allows them).
pub fn layer(origins: Vec<HeaderValue>) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static("x-requested-with"),
        ])
        .expose_headers([header::RETRY_AFTER])
        .max_age(Duration::from_secs(600))
}

/// Layer from env: `None` when `DEV_CORS_ORIGINS` is unset or empty.
pub fn from_env() -> Result<Option<CorsLayer>, String> {
    from_vars(|name| std::env::var(name).ok(), crate::on_lambda())
}

/// [`from_env`] over any variable source (tests).
pub fn from_vars(
    var: impl Fn(&str) -> Option<String>,
    on_lambda: bool,
) -> Result<Option<CorsLayer>, String> {
    let Some(value) = var(DEV_CORS_ENV).filter(|v| !v.trim().is_empty()) else {
        return Ok(None);
    };
    let prod = matches!(var("APP_ENV").as_deref(), Some("prod" | "production"));
    if prod || on_lambda {
        return Err(format!(
            "{DEV_CORS_ENV} is local dev only (refused with APP_ENV=prod and on Lambda; the edge owns CORS)"
        ));
    }
    Ok(Some(layer(parse_origins(&value)?)))
}
