//! Shared HTTP plumbing for the webhook/bot impls: one rustls client and one
//! status -> [`DeliveryError`] mapping.

use std::time::Duration;

use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::Value;

use crate::DeliveryError;

use crate::ChannelKind;

/// Hosts and path prefixes a webhook URL may use, per Channel type.
fn allowed(kind: ChannelKind) -> &'static [(&'static str, &'static str)] {
    match kind {
        ChannelKind::Slack => &[("hooks.slack.com", "/services/")],
        ChannelKind::Discord => &[
            ("discord.com", "/api/webhooks/"),
            ("discordapp.com", "/api/webhooks/"),
        ],
        _ => &[],
    }
}

/// Checks a customer-supplied webhook URL against the allow-list for its
/// Channel type (SSRF guard): `https`, default port, no user info, an allowed
/// host (so never an IP literal, `localhost` or an internal name) and path.
/// Call it before saving a Channel; the webhook impls call it again before
/// every send. The error is a plain reason, without the URL (it is a secret).
pub fn check_webhook_url(kind: ChannelKind, url: &str) -> Result<(), String> {
    if kind == ChannelKind::ActionWebhook {
        return check_public_url(url);
    }
    let parsed =
        reqwest::Url::parse(url).map_err(|_| "webhook URL is not a valid URL".to_owned())?;
    if parsed.scheme() != "https" {
        return Err("webhook URL must use https".to_owned());
    }
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("webhook URL must not set a port or user info".to_owned());
    }
    // Exact host match: IP literals, `localhost` and internal names never pass.
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let ok = allowed(kind)
        .iter()
        .any(|(h, p)| host == *h && parsed.path().starts_with(p));
    if !ok {
        return Err(format!("webhook URL is not a {kind:?} webhook address"));
    }
    Ok(())
}

/// Longest Action Webhook URL we accept.
const PUBLIC_URL_MAX: usize = 2048;

/// Action Webhook: any public HTTPS endpoint. `https`, no user info, port
/// 443 or >= 1024, a dotted host name that is not local (`localhost`,
/// `.local`, `.internal`, ...) or a public IP literal. Host names are
/// checked again at connect time: [`infra_http::public_client`] refuses
/// names that resolve to non-public addresses.
fn check_public_url(url: &str) -> Result<(), String> {
    if url.len() > PUBLIC_URL_MAX {
        return Err("webhook URL is too long".to_owned());
    }
    let parsed =
        reqwest::Url::parse(url).map_err(|_| "webhook URL is not a valid URL".to_owned())?;
    if parsed.scheme() != "https" {
        return Err("webhook URL must use https".to_owned());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("webhook URL must not set user info".to_owned());
    }
    if parsed.port().is_some_and(|p| p != 443 && p < 1024) {
        return Err("webhook URL must use port 443 or a port from 1024".to_owned());
    }
    let host = parsed.host_str().unwrap_or_default();
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    let public = match literal.parse::<std::net::IpAddr>() {
        Ok(ip) => infra_http::is_public_ip(ip),
        Err(_) => {
            let name = host.trim_end_matches('.').to_ascii_lowercase();
            const LOCAL: [&str; 6] = [
                ".localhost",
                ".local",
                ".internal",
                ".lan",
                ".home.arpa",
                ".localdomain",
            ];
            name.contains('.') && !LOCAL.iter().any(|s| name.ends_with(s) || name == s[1..])
        }
    };
    if !public {
        return Err("webhook URL must point to a public host".to_owned());
    }
    Ok(())
}

/// Whether a webhook impl checks URLs before sending. `Unchecked` is for
/// tests and local tools against a fake server; it is ignored (URLs are
/// checked) with `APP_ENV=prod` and on Lambda.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum UrlPolicy {
    #[default]
    Checked,
    Unchecked,
}

impl UrlPolicy {
    pub(crate) fn check(self, kind: ChannelKind, url: &str) -> Result<(), DeliveryError> {
        if self == UrlPolicy::Unchecked && !infra_env::deployed() {
            return Ok(());
        }
        check_webhook_url(kind, url).map_err(DeliveryError::permanent)
    }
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

pub(crate) fn transport_error(err: reqwest::Error) -> DeliveryError {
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
