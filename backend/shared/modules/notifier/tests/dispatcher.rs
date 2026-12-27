//! Dispatcher routing and the recording fake.
#![cfg(feature = "memory")]

use std::sync::Arc;

use infra_notifier::{
    ChannelKind, DeliveryError, Destination, Dispatcher, Notification, Notifier, RecordingNotifier,
    Secret, Severity,
};

fn notification() -> Notification {
    Notification {
        title: "T".into(),
        body: "B".into(),
        severity: Severity::Info,
        links: vec![],
    }
}

#[tokio::test]
async fn routes_each_destination_to_its_channel_notifier() {
    let slack = Arc::new(RecordingNotifier::new());
    let email = Arc::new(RecordingNotifier::new());
    let dispatcher = Dispatcher::new()
        .route(ChannelKind::Slack, slack.clone())
        .route(ChannelKind::Email, email.clone());

    let to_email = Destination::Email {
        to: "ops@example.test".into(),
    };
    dispatcher.send(&to_email, &notification()).await.unwrap();

    assert!(slack.sent().is_empty());
    assert_eq!(email.sent(), vec![(to_email, notification())]);
}

#[tokio::test]
async fn unconfigured_channel_fails_permanently() {
    let err = Dispatcher::new()
        .send(
            &Destination::Telegram {
                chat_id: "42".into(),
            },
            &notification(),
        )
        .await
        .unwrap_err();
    assert!(!err.is_retryable());
}

#[tokio::test]
async fn recording_fake_can_fail_once_then_deliver() {
    let fake = RecordingNotifier::new();
    fake.fail_next(DeliveryError::retryable("HTTP 503"));
    let to = Destination::Discord {
        webhook_url: Secret::new("https://discord.example.test/hook"),
    };

    assert!(
        fake.send(&to, &notification())
            .await
            .unwrap_err()
            .is_retryable()
    );
    fake.send(&to, &notification()).await.unwrap();
    assert_eq!(fake.sent().len(), 1);
}

#[test]
fn secrets_are_redacted_in_debug_output() {
    let to = Destination::Slack {
        webhook_url: Secret::new("https://hooks.slack.example.test/T/B/FAKE-TOKEN"),
    };
    assert!(!format!("{to:?}").contains("FAKE-TOKEN"));
}
