//! Telegram bot sendMessage: HTML formatting and Telegram error bodies.
#![cfg(feature = "telegram")]

use std::time::Duration;

use infra_notifier::{
    DeliveryError, Destination, Link, Notification, Notifier, Secret, Severity, TelegramBot,
};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "123456:FAKE-test-token";

fn bot(server: &MockServer) -> TelegramBot {
    TelegramBot::new(
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
        Secret::new(TOKEN),
    )
    .with_api_base(server.uri())
}

fn to() -> Destination {
    Destination::Telegram {
        chat_id: "-1001234567890".into(),
    }
}

fn notification() -> Notification {
    Notification {
        title: "Budget <80%> reached".into(),
        body: "Estimated Spend R&D: $80 of $100".into(),
        severity: Severity::Warning,
        links: vec![Link {
            label: "Open \"Budget\"".into(),
            url: "https://app.example.test/budget?a=1&b=2".into(),
        }],
    }
}

#[tokio::test]
async fn sends_html_message_to_the_chat() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/sendMessage")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": {}})))
        .expect(1)
        .mount(&server)
        .await;

    bot(&server)
        .send(&to(), &notification())
        .await
        .expect("delivered");

    let body: Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(
        body,
        json!({
            "chat_id": "-1001234567890",
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
            "text": "<b>Budget &lt;80%&gt; reached</b>\n\nEstimated Spend R&amp;D: $80 of $100\n\n\
                <a href=\"https://app.example.test/budget?a=1&amp;b=2\">Open &quot;Budget&quot;</a>",
        })
    );
}

#[tokio::test]
async fn rate_limit_uses_retry_after_from_the_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "ok": false, "error_code": 429,
            "description": "Too Many Requests: retry after 7",
            "parameters": {"retry_after": 7}
        })))
        .mount(&server)
        .await;

    let err = bot(&server).send(&to(), &notification()).await.unwrap_err();
    assert_eq!(
        err,
        DeliveryError::Retryable {
            reason: "Too Many Requests: retry after 7".into(),
            retry_after: Some(Duration::from_secs(7)),
        }
    );
}

#[tokio::test]
async fn unknown_chat_is_permanent_and_reason_has_no_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "ok": false, "error_code": 400, "description": "Bad Request: chat not found"
        })))
        .mount(&server)
        .await;

    let err = bot(&server).send(&to(), &notification()).await.unwrap_err();
    assert_eq!(err, DeliveryError::permanent("Bad Request: chat not found"));
}

#[tokio::test]
async fn timeout_error_does_not_leak_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(500)))
        .mount(&server)
        .await;

    let bot = TelegramBot::new(
        infra_http::client(Duration::from_millis(50)),
        Secret::new(TOKEN),
    )
    .with_api_base(server.uri());
    let err = bot.send(&to(), &notification()).await.unwrap_err();
    assert!(err.is_retryable());
    assert!(!format!("{err} {err:?}").contains("FAKE-test-token"));
}
