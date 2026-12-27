//! PII scrubbing for Sentry events and breadcrumbs (`before_send`,
//! `before_breadcrumb`). Over-redacting is fine; leaking is not.
//!
//! - Text: emails -> `[email]`; bearer tokens, JWTs, Meta access tokens ->
//!   `[token]`; `+`-prefixed phone numbers and bare 11-15 digit runs
//!   (WhatsApp `wa_id`) -> `[phone]`; URL query strings and fragments dropped.
//!   10-digit Unix seconds and 16+ digit Meta ids stay.
//! - Maps (extra, tags, contexts, breadcrumb data, headers): values under a
//!   sensitive key (token, secret, password, authorization, cookie, email,
//!   phone, signature, ...) -> `[Filtered]`, other strings scrubbed as text.
//! - Request: body, query string, cookies and env dropped; sensitive headers
//!   dropped. User: only `id` kept.

use std::sync::LazyLock;

use regex_lite::Regex;
use sentry::protocol::{Breadcrumb, Context, Event, Map, User, Value};

const FILTERED: &str = "[Filtered]";

const SENSITIVE_KEYS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "authorization",
    "cookie",
    "email",
    "phone",
    "wa_id",
    "signature",
    "api_key",
    "apikey",
    "credential",
    "private",
];

static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        // URL query strings / fragments (may carry tokens, codes, emails).
        (r#"(https?://[^\s?#"']+)[?#][^\s"']*"#, "$1"),
        (r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+", "Bearer [token]"),
        (
            r"\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+",
            "[token]",
        ),
        // Meta (Facebook) access tokens.
        (r"\bEAA[A-Za-z0-9]{20,}", "[token]"),
        (r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", "[email]"),
        (r"\+\d[\d\s().-]{6,18}\d", "[phone]"),
        (r"\b\d{11,15}\b", "[phone]"),
    ]
    .into_iter()
    .map(|(re, to)| (Regex::new(re).expect("valid scrub regex"), to))
    .collect()
});

pub fn scrub_text(text: &str) -> String {
    let mut out = text.to_owned();
    for (re, to) in RULES.iter() {
        out = re.replace_all(&out, *to).into_owned();
    }
    out
}

fn is_sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SENSITIVE_KEYS.iter().any(|s| key.contains(s))
}

fn scrub_value(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(scrub_text(&s)),
        Value::Array(items) => Value::Array(items.into_iter().map(scrub_value).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let v = if is_sensitive(&k) {
                        Value::from(FILTERED)
                    } else {
                        scrub_value(v)
                    };
                    (k, v)
                })
                .collect(),
        ),
        other => other,
    }
}

fn scrub_map(map: Map<String, Value>) -> Map<String, Value> {
    map.into_iter()
        .map(|(k, v)| {
            let v = if is_sensitive(&k) {
                Value::from(FILTERED)
            } else {
                scrub_value(v)
            };
            (k, v)
        })
        .collect()
}

fn scrub_string_map(map: Map<String, String>) -> Map<String, String> {
    map.into_iter()
        .map(|(k, v)| {
            let v = if is_sensitive(&k) {
                FILTERED.to_owned()
            } else {
                scrub_text(&v)
            };
            (k, v)
        })
        .collect()
}

fn opt(text: Option<String>) -> Option<String> {
    text.map(|t| scrub_text(&t))
}

pub fn scrub_breadcrumb(mut b: Breadcrumb) -> Breadcrumb {
    b.message = opt(b.message);
    b.data = scrub_map(b.data);
    b
}

pub fn scrub_event(mut e: Event<'static>) -> Event<'static> {
    e.message = opt(e.message);
    e.culprit = opt(e.culprit);
    e.transaction = opt(e.transaction);
    if let Some(entry) = e.logentry.as_mut() {
        entry.message = scrub_text(&entry.message);
        entry.params = std::mem::take(&mut entry.params)
            .into_iter()
            .map(scrub_value)
            .collect();
    }
    for ex in e.exception.values.iter_mut() {
        ex.value = opt(ex.value.take());
    }
    e.user = e.user.take().map(|u| User {
        id: u.id,
        ..Default::default()
    });
    if let Some(req) = e.request.as_mut() {
        if let Some(url) = req.url.as_mut() {
            url.set_query(None);
            url.set_fragment(None);
        }
        req.data = None;
        req.query_string = None;
        req.cookies = None;
        req.env = Map::new();
        req.headers = std::mem::take(&mut req.headers)
            .into_iter()
            .filter(|(k, _)| !is_sensitive(k))
            .map(|(k, v)| (k, scrub_text(&v)))
            .collect();
    }
    e.extra = scrub_map(std::mem::take(&mut e.extra));
    e.tags = scrub_string_map(std::mem::take(&mut e.tags));
    e.contexts = std::mem::take(&mut e.contexts)
        .into_iter()
        .map(|(k, c)| {
            let c = match c {
                Context::Other(map) => Context::Other(scrub_map(map)),
                other => other,
            };
            (k, c)
        })
        .collect();
    e.breadcrumbs.values = std::mem::take(&mut e.breadcrumbs.values)
        .into_iter()
        .map(scrub_breadcrumb)
        .collect();
    e
}
