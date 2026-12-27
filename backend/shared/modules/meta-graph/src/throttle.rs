//! Reading Meta's answer: error class (throttled, transient, bad token, no
//! access) and how long Meta asks us to wait. Pure functions, no I/O.
//!
//! Sources (Graph API "Rate Limiting" and "Handling Errors" docs):
//! - throttling codes: 4 (app), 17 (user), 32 (page), 613 (custom),
//!   80004/80008 (business use case, 80008 = WhatsApp Business Account),
//!   130429 (Cloud API throughput); HTTP 429.
//! - wait hints: `Retry-After` (seconds) and `X-Business-Use-Case-Usage`
//!   `estimated_time_to_regain_access` (minutes).
//! - transient: codes 1, 2, `is_transient: true`, HTTP 5xx.
//! - bad token: code 190 (any subcode), 102, 463, 467.
//! - no permission: 3, 10, 200-299; object missing or not visible: 100/33.

use std::time::Duration;

use serde::Deserialize;

const THROTTLE_CODES: &[i64] = &[4, 17, 32, 613, 80004, 80008, 130429];
const TOKEN_CODES: &[i64] = &[190, 102, 463, 467];

/// The `error` object of a Graph API error body.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GraphErrorBody {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub code: i64,
    #[serde(default)]
    pub error_subcode: Option<i64>,
    #[serde(default)]
    pub is_transient: bool,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    error: GraphErrorBody,
}

/// Parses `{"error": {...}}`; `None` when the body has no such object.
pub fn parse_error(body: &[u8]) -> Option<GraphErrorBody> {
    serde_json::from_slice::<Envelope>(body)
        .ok()
        .map(|e| e.error)
}

/// What a failed answer means for the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Meta throttles us: wait, then retry.
    Throttled,
    /// Meta had a temporary problem: retry soon.
    Transient,
    /// The access token is invalid, expired or revoked.
    InvalidToken,
    /// The token lacks a permission for this call.
    PermissionDenied,
    /// The object does not exist or the token cannot see it.
    NotFound,
    /// Anything else (bad request): do not retry.
    Other,
}

pub fn classify(status: u16, error: Option<&GraphErrorBody>) -> Class {
    if let Some(e) = error {
        if THROTTLE_CODES.contains(&e.code) {
            return Class::Throttled;
        }
        if TOKEN_CODES.contains(&e.code) {
            return Class::InvalidToken;
        }
        if e.code == 100 && e.error_subcode == Some(33) {
            return Class::NotFound;
        }
        if e.code == 3 || e.code == 10 || (200..=299).contains(&e.code) {
            return Class::PermissionDenied;
        }
        if e.is_transient || e.code == 1 || e.code == 2 {
            return Class::Transient;
        }
    }
    match status {
        429 => Class::Throttled,
        401 => Class::InvalidToken,
        403 => Class::PermissionDenied,
        404 => Class::NotFound,
        500..=599 => Class::Transient,
        _ => Class::Other,
    }
}

/// The longest wait Meta asks for: `Retry-After` seconds, or the largest
/// `estimated_time_to_regain_access` (minutes) in `X-Business-Use-Case-Usage`.
pub fn wait_hint(retry_after: Option<&str>, business_usage: Option<&str>) -> Option<Duration> {
    let retry_after = retry_after
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let usage = business_usage
        .and_then(regain_minutes)
        .map(|m| Duration::from_secs(m * 60));
    match (retry_after, usage) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// `{"<business id>": [{"type": "...", "estimated_time_to_regain_access": 5}]}`.
fn regain_minutes(header: &str) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_str(header).ok()?;
    value
        .as_object()?
        .values()
        .filter_map(|v| v.as_array())
        .flatten()
        .filter_map(|entry| entry.get("estimated_time_to_regain_access")?.as_u64())
        .filter(|m| *m > 0)
        .max()
}

/// Retries for throttled and transient answers. A wait Meta asks for that
/// is longer than `max_wait` is not slept: the call fails with
/// `Error::RateLimited` so the caller can come back later (an HTTP request
/// cannot wait minutes; a scheduled poll picks it up next run).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total tries, the first one included (>= 1).
    pub max_attempts: u32,
    /// Backoff without a hint: `base_delay * 2^(try - 1)`.
    pub base_delay: Duration,
    /// Longest single wait we sleep.
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    /// 3 tries, 500 ms then 1 s backoff, sleep at most 5 s at a time.
    fn default() -> Self {
        RetryPolicy {
            max_attempts: 3,
            base_delay: Duration::from_millis(500),
            max_wait: Duration::from_secs(5),
        }
    }
}

impl RetryPolicy {
    /// Tests: as many tries, nearly no sleeping.
    pub fn fast() -> Self {
        RetryPolicy {
            max_attempts: 3,
            base_delay: Duration::from_millis(1),
            max_wait: Duration::from_millis(50),
        }
    }

    /// Wait before try `attempt + 1` (`attempt` = tries done, >= 1), or
    /// `None` = give up now. `hint` is Meta's own wait ([`wait_hint`]).
    pub fn next_wait(&self, attempt: u32, hint: Option<Duration>) -> Option<Duration> {
        if attempt >= self.max_attempts {
            return None;
        }
        let backoff = self
            .base_delay
            .saturating_mul(2u32.saturating_pow(attempt.saturating_sub(1)));
        let wait = hint.map_or(backoff, |h| h.max(backoff));
        (wait <= self.max_wait).then_some(wait)
    }
}
