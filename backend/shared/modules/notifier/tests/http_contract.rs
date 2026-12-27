//! Seam 3 contract for every HTTP notifier (Slack, Discord, Telegram):
//! 2xx -> delivered; 429 / 5xx / timeout -> retryable; other 4xx -> permanent.
//! Error reasons never contain the secret in the URL.
#![cfg(all(feature = "slack", feature = "discord", feature = "telegram"))]

use std::time::Duration;

use infra_notifier::{
    DeliveryError, Destination, DiscordWebhook, Notification, Notifier, Secret, Severity,
    SlackWebhook, TelegramBot,
};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::any};

const SECRET: &str = "FAKE-SECRET-123";

#[derive(Clone, Copy, Debug)]
enum Impl {
    Slack,
    Discord,
    Telegram,
}

const ALL: [Impl; 3] = [Impl::Slack, Impl::Discord, Impl::Telegram];

fn subject(which: Impl, base: &str, timeout: Duration) -> (Box<dyn Notifier>, Destination) {
    let client = infra_http::client(timeout);
    let url = Secret::new(format!("{base}/hook/{SECRET}"));
    match which {
        Impl::Slack => (
            Box::new(SlackWebhook::new(client).with_unchecked_urls()),
            Destination::Slack { webhook_url: url },
        ),
        Impl::Discord => (
            Box::new(DiscordWebhook::new(client).with_unchecked_urls()),
            Destination::Discord { webhook_url: url },
        ),
        Impl::Telegram => (
            Box::new(TelegramBot::new(client, Secret::new(SECRET)).with_api_base(base)),
            Destination::Telegram {
                chat_id: "42".into(),
            },
        ),
    }
}

fn notification() -> Notification {
    Notification {
        title: "Test".into(),
        body: "Body".into(),
        severity: Severity::Info,
        links: vec![],
    }
}

async fn send_with(
    which: Impl,
    response: ResponseTemplate,
    timeout: Duration,
) -> Result<(), DeliveryError> {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(response)
        .mount(&server)
        .await;
    let (notifier, to) = subject(which, &server.uri(), timeout);
    notifier.send(&to, &notification()).await
}

fn assert_no_secret(which: Impl, err: &DeliveryError) {
    let shown = format!("{err} {err:?}");
    assert!(
        !shown.contains(SECRET),
        "{which:?} leaked the secret: {shown}"
    );
}

#[tokio::test]
async fn success_status_is_delivered() {
    for which in ALL {
        let ok = ResponseTemplate::new(200).set_body_string(r#"{"ok":true}"#);
        assert_eq!(
            send_with(which, ok, infra_http::DEFAULT_TIMEOUT).await,
            Ok(()),
            "{which:?}"
        );
    }
}

#[tokio::test]
async fn rate_limit_is_retryable_with_retry_after() {
    for which in ALL {
        let response = ResponseTemplate::new(429).insert_header("Retry-After", "3");
        let err = send_with(which, response, infra_http::DEFAULT_TIMEOUT)
            .await
            .unwrap_err();
        match &err {
            DeliveryError::Retryable { retry_after, .. } => {
                assert_eq!(*retry_after, Some(Duration::from_secs(3)), "{which:?}")
            }
            other => panic!("{which:?}: expected retryable, got {other:?}"),
        }
        assert_no_secret(which, &err);
    }
}

#[tokio::test]
async fn server_errors_are_retryable() {
    for which in ALL {
        for status in [500, 502, 503] {
            let err = send_with(
                which,
                ResponseTemplate::new(status),
                infra_http::DEFAULT_TIMEOUT,
            )
            .await
            .unwrap_err();
            assert!(err.is_retryable(), "{which:?} {status}: {err:?}");
            assert_no_secret(which, &err);
        }
    }
}

#[tokio::test]
async fn client_errors_are_permanent() {
    for which in ALL {
        for status in [400, 403, 404, 410] {
            let response = ResponseTemplate::new(status).set_body_string("invalid_token");
            let err = send_with(which, response, infra_http::DEFAULT_TIMEOUT)
                .await
                .unwrap_err();
            assert!(!err.is_retryable(), "{which:?} {status}: {err:?}");
            assert_no_secret(which, &err);
        }
    }
}

#[tokio::test]
async fn timeout_is_retryable() {
    for which in ALL {
        let slow = ResponseTemplate::new(200).set_delay(Duration::from_millis(500));
        let err = send_with(which, slow, Duration::from_millis(50))
            .await
            .unwrap_err();
        assert!(err.is_retryable(), "{which:?}: {err:?}");
        assert_no_secret(which, &err);
    }
}

#[tokio::test]
async fn unreachable_server_is_retryable() {
    for which in ALL {
        // A port nobody listens on (bound, then released).
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (notifier, to) = subject(
            which,
            &format!("http://127.0.0.1:{port}"),
            infra_http::DEFAULT_TIMEOUT,
        );
        let err = notifier.send(&to, &notification()).await.unwrap_err();
        assert!(err.is_retryable(), "{which:?}: {err:?}");
        assert_no_secret(which, &err);
    }
}
