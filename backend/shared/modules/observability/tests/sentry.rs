//! Seam 3 for the Sentry part of `infra-observability`: config from env and
//! the PII scrubber every event and breadcrumb passes through.

use infra_observability::SentryConfig;
use infra_observability::scrub::{scrub_breadcrumb, scrub_event, scrub_text};
use sentry::protocol::{Breadcrumb, Context, Event, Exception, LogEntry, Request, User, Value};

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |k| {
        pairs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| (*v).to_owned())
    }
}

#[test]
fn sentry_is_off_without_a_dsn() {
    assert!(SentryConfig::from_lookup(env(&[])).is_none());
    assert!(SentryConfig::from_lookup(env(&[("SENTRY_DSN", "  ")])).is_none());
}

#[test]
fn environment_defaults_to_app_env_and_release_comes_from_env() {
    let c = SentryConfig::from_lookup(env(&[
        ("SENTRY_DSN", "https://key@o1.ingest.sentry.io/1"),
        ("APP_ENV", "prod"),
        ("SENTRY_RELEASE", "saas-template@abc123"),
    ]))
    .unwrap();
    assert_eq!(c.dsn, "https://key@o1.ingest.sentry.io/1");
    assert_eq!(c.environment, "prod");
    assert_eq!(c.release.as_deref(), Some("saas-template@abc123"));

    let c = SentryConfig::from_lookup(env(&[
        ("SENTRY_DSN", "https://key@o1.ingest.sentry.io/1"),
        ("APP_ENV", "prod"),
        ("SENTRY_ENVIRONMENT", "staging"),
    ]))
    .unwrap();
    assert_eq!(c.environment, "staging");
    assert_eq!(c.release, None);

    let c = SentryConfig::from_lookup(env(&[("SENTRY_DSN", "https://k@o1.ingest.sentry.io/1")]))
        .unwrap();
    assert_eq!(c.environment, "local");
}

#[test]
fn init_without_dsn_keeps_sentry_off() {
    let guard = infra_observability::init();
    assert!(!guard.sentry_enabled());
}

#[test]
fn text_loses_emails_tokens_and_integrations() {
    let s = scrub_text(
        "user Ana.B+x@Example.co.uk sent Authorization: Bearer abc.def-ghi from +1 650-555-1234",
    );
    assert!(!s.contains("Example.co.uk"), "{s}");
    assert!(!s.contains("abc.def-ghi"), "{s}");
    assert!(!s.contains("555"), "{s}");
    assert!(
        s.contains("[email]") && s.contains("[token]") && s.contains("[phone]"),
        "{s}"
    );

    let jwt = scrub_text("token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl rejected");
    assert_eq!(jwt, "token [token] rejected");

    // WhatsApp wa_id: bare digits with country code.
    assert_eq!(scrub_text("from 16505551234"), "from [phone]");
}

#[test]
fn text_keeps_ids_and_timestamps_needed_for_debugging() {
    let s = "wamid.HBgLMTY1MDU1NTEyMzQVAgARGBI account 102290129340398 at 1767225600 ws_01JH";
    // 10-digit Unix seconds and 15+ digit Meta ids stay (Meta ids are strings, never phones).
    assert_eq!(scrub_text("at 1767225600"), "at 1767225600");
    assert_eq!(
        scrub_text("account 1022901293403981"),
        "account 1022901293403981"
    );
    assert!(scrub_text(s).contains("ws_01JH"));
}

#[test]
fn event_drops_request_details_and_user_email() {
    let mut headers = sentry::protocol::Map::new();
    headers.insert("authorization".into(), "Bearer secret".into());
    headers.insert("content-type".into(), "application/json".into());
    let mut extra = sentry::protocol::Map::new();
    extra.insert("access_token".into(), Value::from("EAAG-secret"));
    extra.insert("note".into(), Value::from("owner a@b.io"));
    let mut fields = sentry::protocol::Map::new();
    fields.insert("email".into(), Value::from("a@b.io"));
    fields.insert("status".into(), Value::from(503));
    let mut contexts = sentry::protocol::Map::new();
    contexts.insert("Rust Tracing Fields".into(), Context::Other(fields));
    let mut tags = sentry::protocol::Map::new();
    tags.insert("phone".into(), "+84 90 123 4567".into());
    tags.insert("domain".into(), "billing".into());

    let event = Event {
        message: Some("signup failed for a@b.io".into()),
        logentry: Some(LogEntry {
            message: "user %s".into(),
            params: vec![Value::from("a@b.io")],
        }),
        user: Some(User {
            id: Some("user_1".into()),
            email: Some("a@b.io".into()),
            username: Some("Ana".into()),
            ..Default::default()
        }),
        request: Some(Request {
            url: Some(
                "https://api.example.com/workspace?token=abc"
                    .parse()
                    .unwrap(),
            ),
            method: Some("POST".into()),
            data: Some("{\"email\":\"a@b.io\"}".into()),
            query_string: Some("token=abc".into()),
            cookies: Some("refresh=xyz".into()),
            headers,
            ..Default::default()
        }),
        exception: vec![Exception {
            ty: "Error".into(),
            value: Some("no member +84901234567".into()),
            ..Default::default()
        }]
        .into(),
        extra,
        contexts,
        tags,
        breadcrumbs: vec![Breadcrumb {
            message: Some("login a@b.io".into()),
            ..Default::default()
        }]
        .into(),
        ..Default::default()
    };

    let e = scrub_event(event);
    let json = serde_json::to_string(&e).unwrap();
    for leaked in ["a@b.io", "secret", "xyz", "token=abc", "4567", "Ana"] {
        assert!(!json.contains(leaked), "{leaked} leaked: {json}");
    }
    let user = e.user.unwrap();
    assert_eq!(user.id.as_deref(), Some("user_1"));
    let req = e.request.unwrap();
    assert_eq!(req.method.as_deref(), Some("POST"));
    assert_eq!(
        req.url.unwrap().as_str(),
        "https://api.example.com/workspace"
    );
    assert_eq!(
        req.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    assert_eq!(e.tags.get("domain").map(String::as_str), Some("billing"));
    assert!(json.contains("503"), "non-PII fields stay: {json}");
}

#[test]
fn breadcrumb_text_and_data_are_scrubbed() {
    let mut data = sentry::protocol::Map::new();
    data.insert("url".into(), Value::from("https://x.io/a?code=123456"));
    data.insert("password".into(), Value::from("hunter2"));
    let b = scrub_breadcrumb(Breadcrumb {
        message: Some("mail to z@y.io".into()),
        data,
        ..Default::default()
    });
    let json = serde_json::to_string(&b).unwrap();
    assert!(
        !json.contains("z@y.io") && !json.contains("hunter2") && !json.contains("123456"),
        "{json}"
    );
    assert!(json.contains("https://x.io/a"), "{json}");
}
