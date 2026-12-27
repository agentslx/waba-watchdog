//! SSRF guard: Slack and Discord webhooks post only to their own addresses.
#![cfg(all(feature = "slack", feature = "discord"))]

use infra_notifier::{
    ChannelKind, DeliveryError, Destination, DiscordWebhook, Notification, Notifier, Secret,
    Severity, SlackWebhook, check_webhook_url,
};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers::any};

#[test]
fn only_the_channel_webhook_hosts_and_paths_pass() {
    let ok = [
        (
            ChannelKind::Slack,
            "https://hooks.slack.com/services/T000/B000/XXXX",
        ),
        (
            ChannelKind::Discord,
            "https://discord.com/api/webhooks/1/abc",
        ),
        (
            ChannelKind::Discord,
            "https://discordapp.com/api/webhooks/1/abc",
        ),
    ];
    for (kind, url) in ok {
        assert_eq!(check_webhook_url(kind, url), Ok(()), "{url}");
    }
    let bad = [
        (ChannelKind::Slack, "http://hooks.slack.com/services/T/B/X"),
        (
            ChannelKind::Slack,
            "https://hooks.slack.com:8443/services/T/B/X",
        ),
        (
            ChannelKind::Slack,
            "https://u:p@hooks.slack.com/services/T/B/X",
        ),
        (ChannelKind::Slack, "https://hooks.slack.com/api/other"),
        (
            ChannelKind::Slack,
            "https://hooks.slack.com.evil.example/services/x",
        ),
        (ChannelKind::Slack, "https://discord.com/api/webhooks/1/abc"),
        (
            ChannelKind::Discord,
            "https://hooks.slack.com/services/T/B/X",
        ),
        (
            ChannelKind::Discord,
            "http://169.254.169.254/latest/meta-data",
        ),
        (ChannelKind::Discord, "https://127.0.0.1/api/webhooks/1/abc"),
        (ChannelKind::Discord, "https://[::1]/api/webhooks/1/abc"),
        (ChannelKind::Discord, "https://localhost/api/webhooks/1/abc"),
        (
            ChannelKind::Telegram,
            "https://api.telegram.org/bot1/sendMessage",
        ),
        (ChannelKind::Slack, "not a url"),
    ];
    for (kind, url) in bad {
        let err = check_webhook_url(kind, url).unwrap_err();
        assert!(!err.contains(url), "reason must not carry the URL: {err}");
    }
}

#[tokio::test]
async fn a_disallowed_url_is_never_contacted() {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let client = infra_http::client(infra_http::DEFAULT_TIMEOUT);
    let n = Notification {
        title: "t".into(),
        body: "b".into(),
        severity: Severity::Info,
        links: vec![],
    };
    let url = || Secret::new(format!("{}/services/x", server.uri()));
    let slack = SlackWebhook::new(client.clone())
        .send(&Destination::Slack { webhook_url: url() }, &n)
        .await;
    let discord = DiscordWebhook::new(client)
        .send(&Destination::Discord { webhook_url: url() }, &n)
        .await;
    for res in [slack, discord] {
        assert!(
            matches!(res, Err(DeliveryError::Permanent { .. })),
            "{res:?}"
        );
    }
}
