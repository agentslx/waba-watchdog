//! Slack incoming webhook: message shape, checked at the fake HTTP server.
#![cfg(feature = "slack")]

use infra_notifier::{Destination, Link, Notification, Notifier, Secret, Severity, SlackWebhook};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn notification() -> Notification {
    Notification {
        title: "Template order_update reclassified".into(),
        body: "Category changed: Utility -> Marketing <now> & *billed*".into(),
        severity: Severity::Critical,
        links: vec![Link {
            label: "Open Playbook".into(),
            url: "https://app.example.test/alerts/a1".into(),
        }],
    }
}

#[tokio::test]
async fn posts_blocks_with_escaped_mrkdwn_and_link_buttons() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/services/T0/B0/fake"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .expect(1)
        .mount(&server)
        .await;

    let to = Destination::Slack {
        webhook_url: Secret::new(format!("{}/services/T0/B0/fake", server.uri())),
    };
    SlackWebhook::new(infra_http::client(infra_http::DEFAULT_TIMEOUT))
        .with_unchecked_urls()
        .send(&to, &notification())
        .await
        .expect("delivered");

    let body: Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(body["text"], "Template order_update reclassified");
    let attachment = &body["attachments"][0];
    assert_eq!(attachment["color"], "#DC2626");
    let blocks = &attachment["blocks"];
    assert_eq!(
        blocks[0],
        json!({"type": "header", "text": {"type": "plain_text", "text": "Template order_update reclassified"}})
    );
    assert_eq!(
        blocks[1]["text"],
        json!({"type": "mrkdwn", "text": "Category changed: Utility -&gt; Marketing &lt;now&gt; &amp; *billed*"})
    );
    assert_eq!(
        blocks[2]["elements"][0],
        json!({
            "type": "button",
            "text": {"type": "plain_text", "text": "Open Playbook"},
            "url": "https://app.example.test/alerts/a1"
        })
    );
}

#[tokio::test]
async fn sends_only_to_slack_destinations() {
    let err = SlackWebhook::new(infra_http::client(infra_http::DEFAULT_TIMEOUT))
        .with_unchecked_urls()
        .send(
            &Destination::Email {
                to: "ops@example.test".into(),
            },
            &notification(),
        )
        .await
        .unwrap_err();
    assert!(!err.is_retryable());
}
