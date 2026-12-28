//! Action Webhook: a signed JSON POST to any public HTTPS endpoint (SSRF
//! guard), checked at a fake receiver.
#![cfg(feature = "action_webhook")]

use std::time::Duration;

use infra_notifier::{
    ActionWebhook, ChannelKind, DeliveryError, Destination, MAX_BODY_BYTES, Notification, Notifier,
    Secret, Severity, check_webhook_url,
};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn unused() -> Notification {
    Notification {
        title: String::new(),
        body: String::new(),
        severity: Severity::Info,
        links: vec![],
    }
}

fn to(url: String, body: &str) -> Destination {
    Destination::ActionWebhook {
        url: Secret::new(url),
        body: body.to_owned(),
        headers: vec![("X-Test-Signature".into(), "v1=abc".into())],
    }
}

#[test]
fn any_public_https_endpoint_passes_internal_ones_do_not() {
    let ok = [
        "https://n8n.example.com/webhook/3f2a",
        "https://hook.eu1.make.com/abc123",
        "https://example.com:8443/hooks",
        "https://example.com:443/x",
        "https://8.8.8.8/x",
        "https://[2606:4700:4700::1111]/x",
    ];
    for url in ok {
        assert_eq!(
            check_webhook_url(ChannelKind::ActionWebhook, url),
            Ok(()),
            "{url}"
        );
    }
    let bad = [
        "http://n8n.example.com/webhook",
        "https://user:pw@n8n.example.com/x",
        "https://example.com:22/x",
        "https://localhost/x",
        "https://app.localhost/x",
        "https://printer.local/x",
        "https://metadata.google.internal/x",
        "https://intranet/x",
        "https://127.0.0.1/x",
        "https://10.0.0.1/x",
        "https://169.254.169.254/latest/meta-data",
        "https://[::1]/x",
        "https://[fd00:ec2::254]/x",
        "https://[::ffff:127.0.0.1]/x",
        "ftp://example.com/x",
        "not a url",
    ];
    for url in bad {
        assert!(
            check_webhook_url(ChannelKind::ActionWebhook, url).is_err(),
            "{url}"
        );
    }
    let long = format!("https://example.com/{}", "a".repeat(2100));
    assert!(check_webhook_url(ChannelKind::ActionWebhook, &long).is_err());
}

#[tokio::test]
async fn posts_the_body_with_its_headers_as_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/hook"))
        .and(header("content-type", "application/json"))
        .and(header("x-test-signature", "v1=abc"))
        .respond_with(ResponseTemplate::new(202))
        .expect(1)
        .mount(&server)
        .await;
    ActionWebhook::new(infra_http::client(Duration::from_secs(2)))
        .with_unchecked_urls()
        .send(
            &to(format!("{}/hook", server.uri()), r#"{"a":1}"#),
            &unused(),
        )
        .await
        .expect("delivered");
    let got = &server.received_requests().await.unwrap()[0];
    assert_eq!(got.body, br#"{"a":1}"#);
}

#[tokio::test]
async fn maps_answers_to_retry_or_failure_and_never_follows_redirects() {
    let server = MockServer::start().await;
    for (p, status) in [("/busy", 503), ("/gone", 410), ("/moved", 301)] {
        Mock::given(path(p))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("location", "https://169.254.169.254/")
                    .insert_header("retry-after", "7")
                    .set_body_string("x".repeat(100_000)),
            )
            .mount(&server)
            .await;
    }
    let hook = ActionWebhook::new(infra_http::client(Duration::from_secs(2))).with_unchecked_urls();
    let send = |p: &str| {
        let d = to(format!("{}{p}", server.uri()), "{}");
        let hook = &hook;
        async move { hook.send(&d, &unused()).await }
    };
    match send("/busy").await {
        Err(DeliveryError::Retryable {
            retry_after,
            reason,
        }) => {
            assert_eq!(retry_after, Some(Duration::from_secs(7)));
            assert!(reason.len() < 300, "response is cut: {}", reason.len());
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        send("/gone").await,
        Err(DeliveryError::Permanent { .. })
    ));
    assert!(matches!(
        send("/moved").await,
        Err(DeliveryError::Permanent { .. })
    ));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn refuses_internal_urls_and_oversized_bodies_without_sending() {
    let server = MockServer::start().await;
    let hook = ActionWebhook::new(infra_http::public_client(Duration::from_secs(2)));
    // Checked policy: a 127.0.0.1 server is never called.
    let err = hook
        .send(&to(format!("{}/hook", server.uri()), "{}"), &unused())
        .await
        .unwrap_err();
    assert!(!err.is_retryable(), "{err:?}");
    let big = "x".repeat(MAX_BODY_BYTES + 1);
    let err = ActionWebhook::new(infra_http::client(Duration::from_secs(2)))
        .with_unchecked_urls()
        .send(&to(format!("{}/hook", server.uri()), &big), &unused())
        .await
        .unwrap_err();
    assert!(!err.is_retryable(), "{err:?}");
    assert!(server.received_requests().await.unwrap().is_empty());
}
