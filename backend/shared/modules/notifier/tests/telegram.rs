//! Telegram bot sendMessage: HTML formatting and Telegram error bodies;
//! getUpdates (chat linking).
#![cfg(feature = "telegram")]

use std::time::Duration;

use infra_notifier::{
    ChatMessage, DeliveryError, Destination, Link, Notification, Notifier, Secret, Severity,
    TelegramBot,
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

#[tokio::test]
async fn reads_chat_messages_after_the_offset() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{TOKEN}/getUpdates")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": [
            {"update_id": 41, "message": {"message_id": 1, "text": "/start@WatchdogBot abc123",
                "chat": {"id": -1001234567890_i64, "type": "supergroup", "title": "Ops <team>"}}},
            {"update_id": 42, "my_chat_member": {"chat": {"id": 5, "type": "group"}}},
            {"update_id": 43, "message": {"message_id": 2, "text": "/start xyz",
                "chat": {"id": 777, "type": "private", "first_name": "Lan", "username": "lan_ops"}}},
            {"update_id": 44, "message": {"message_id": 3,
                "chat": {"id": 778, "type": "private", "first_name": "Photo"}}}
        ]})))
        .expect(1)
        .mount(&server)
        .await;

    let updates = bot(&server).updates(Some(41)).await.expect("read");
    assert_eq!(updates.next_offset, Some(45));
    assert_eq!(
        updates.messages,
        vec![
            ChatMessage {
                update_id: 41,
                chat_id: "-1001234567890".into(),
                chat_title: "Ops <team>".into(),
                text: "/start@WatchdogBot abc123".into(),
            },
            ChatMessage {
                update_id: 43,
                chat_id: "777".into(),
                chat_title: "Lan".into(),
                text: "/start xyz".into(),
            },
        ]
    );
    let body: Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(
        body,
        json!({"offset": 41, "timeout": 0, "limit": 100, "allowed_updates": ["message"]})
    );
}

#[tokio::test]
async fn no_updates_keeps_the_offset() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": []})))
        .mount(&server)
        .await;
    let updates = bot(&server).updates(None).await.expect("read");
    assert_eq!(updates.next_offset, None);
    assert!(updates.messages.is_empty());
}

#[tokio::test]
async fn reading_updates_while_a_webhook_is_set_fails_without_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "ok": false, "error_code": 409,
            "description": "Conflict: can't use getUpdates method while webhook is active"
        })))
        .mount(&server)
        .await;
    let err = bot(&server).updates(None).await.unwrap_err();
    assert!(!err.is_retryable());
    assert!(!format!("{err:?}").contains("FAKE-test-token"));
}
