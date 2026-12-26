//! Shared HTTP plumbing for the webhook/bot impls: one rustls client and one
//! status -> [`DeliveryError`] mapping.

use std::time::Duration;

use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::Value;

use crate::DeliveryError;

/// Per-request timeout used in production.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// The HTTP client for all webhook/bot notifiers. Build once per Lambda and
/// clone it into each impl (clones share the connection pool).
pub fn http_client(timeout: Duration) -> Client {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(5)))
        .user_agent(concat!("waba-watchdog/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("static reqwest config is valid")
}

/// A failed response: status, headers, body text (for the reason).
pub(crate) struct Failure {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

/// POSTs JSON. Returns the 2xx body, or the mapped failure. `url` may carry a
/// secret, so it never ends up in an error reason.
pub(crate) async fn post_json(
    client: &Client,
    url: &str,
    payload: &Value,
    classify: impl FnOnce(&Failure) -> Option<DeliveryError>,
) -> Result<String, DeliveryError> {
    let response = client
        .post(url)
        .json(payload)
        .send()
        .await
        .map_err(transport_error)?;
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.text().await.unwrap_or_default();
    if status.is_success() {
        return Ok(body);
    }
    let failure = Failure {
        status,
        headers,
        body,
    };
    Err(classify(&failure).unwrap_or_else(|| by_status(&failure)))
}

/// 408 / 429 / 5xx -> retryable (with `Retry-After` if given); other 4xx -> permanent.
pub(crate) fn by_status(failure: &Failure) -> DeliveryError {
    let reason = format!(
        "HTTP {}: {}",
        failure.status.as_u16(),
        snippet(&failure.body)
    );
    let status = failure.status;
    if status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::REQUEST_TIMEOUT
        || status.is_server_error()
    {
        DeliveryError::Retryable {
            reason,
            retry_after: retry_after_header(&failure.headers),
        }
    } else {
        DeliveryError::permanent(reason)
    }
}

fn transport_error(err: reqwest::Error) -> DeliveryError {
    // A bad URL can never succeed; timeouts, connect and I/O errors may.
    let builder = err.is_builder();
    // `without_url`: webhook URLs and the Telegram path carry tokens.
    let reason = err.without_url().to_string();
    if builder {
        DeliveryError::permanent(reason)
    } else {
        DeliveryError::retryable(reason)
    }
}

fn retry_after_header(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    seconds(value.trim().parse::<f64>().ok()?)
}

pub(crate) fn seconds(secs: f64) -> Option<Duration> {
    (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs))
}

/// Short, single-line excerpt of a response body for error reasons.
pub(crate) fn snippet(body: &str) -> String {
    let one_line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::text::truncate(&one_line, 200)
}
