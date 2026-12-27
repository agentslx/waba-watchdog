//! Discord webhook: embed shape, checked at the fake HTTP server.
#![cfg(feature = "discord")]

use infra_notifier::{Destination, DiscordWebhook, Link, Notification, Notifier, Secret, Severity};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn posts_one_embed_with_color_links_and_no_mentions() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/webhooks/1/fake"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let to = Destination::Discord {
        webhook_url: Secret::new(format!("{}/api/webhooks/1/fake", server.uri())),
    };
    let notification = Notification {
        title: "Quality Rating dropped".into(),
        body: "Phone Number +1 555 *0100* is now YELLOW. @everyone".into(),
        severity: Severity::Warning,
        links: vec![
            Link {
                label: "Open Alert".into(),
                url: "https://app.example.test/alerts/a2".into(),
            },
            Link {
                label: "Playbook [EN]".into(),
                url: "https://app.example.test/playbooks/quality_(drop)".into(),
            },
        ],
    };
    DiscordWebhook::new(infra_http::client(infra_http::DEFAULT_TIMEOUT))
        .with_unchecked_urls()
        .send(&to, &notification)
        .await
        .expect("delivered");

    let body: Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(
        body,
        json!({
            "allowed_mentions": {"parse": []},
            "embeds": [{
                "title": "Quality Rating dropped",
                "description": "Phone Number +1 555 \\*0100\\* is now YELLOW. @everyone\n\n\
                    [Open Alert](https://app.example.test/alerts/a2)\n\
                    [Playbook \\[EN\\]](https://app.example.test/playbooks/quality_%28drop%29)",
                "color": 0xF59E0B,
            }]
        })
    );
}
