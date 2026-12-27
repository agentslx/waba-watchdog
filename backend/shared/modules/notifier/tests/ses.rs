//! SES email: the real SDK client pointed at a fake SES v2 endpoint.
#![cfg(feature = "ses")]

use std::time::Duration;

use aws_sdk_sesv2::config::retry::RetryConfig;
use aws_sdk_sesv2::config::timeout::TimeoutConfig;
use aws_sdk_sesv2::config::{BehaviorVersion, Credentials, Region};
use infra_notifier::{Destination, Link, Notification, Notifier, SesEmail, Severity};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn ses(server: &MockServer, timeout: Duration) -> SesEmail {
    let config = aws_sdk_sesv2::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new("us-east-1"))
        .credentials_provider(Credentials::new(
            "AKIDFAKE",
            "fake-secret",
            None,
            None,
            "test",
        ))
        .endpoint_url(server.uri())
        .retry_config(RetryConfig::disabled())
        .timeout_config(TimeoutConfig::builder().operation_timeout(timeout).build())
        .build();
    SesEmail::new(
        aws_sdk_sesv2::Client::from_conf(config),
        "SaaS Template <alerts@example.test>",
    )
}

fn to() -> Destination {
    Destination::Email {
        to: "ops@example.test".into(),
    }
}

fn notification() -> Notification {
    Notification {
        title: "Report <order_update>\nready".into(),
        body: "Usage -> totals & more.\nOpen it in the app.".into(),
        severity: Severity::Critical,
        links: vec![Link {
            label: "Open report".into(),
            url: "https://app.example.test/reports/a1?x=1&y=2".into(),
        }],
    }
}

async fn reply_with(server: &MockServer, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path("/v2/email/outbound-emails"))
        .respond_with(response)
        .mount(server)
        .await;
}

fn ses_error(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status)
        .insert_header("x-amzn-ErrorType", code)
        .set_body_json(json!({"message": format!("fake {code}")}))
}

#[tokio::test]
async fn sends_subject_text_and_html() {
    let server = MockServer::start().await;
    reply_with(
        &server,
        ResponseTemplate::new(200).set_body_json(json!({"MessageId": "m-1"})),
    )
    .await;

    ses(&server, Duration::from_secs(5))
        .send(&to(), &notification())
        .await
        .expect("delivered");

    let body: Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(
        body["FromEmailAddress"],
        "SaaS Template <alerts@example.test>"
    );
    assert_eq!(
        body["Destination"]["ToAddresses"],
        json!(["ops@example.test"])
    );
    let simple = &body["Content"]["Simple"];
    // Header injection guard: no line breaks in the subject.
    assert_eq!(simple["Subject"]["Data"], "Report <order_update> ready");
    assert_eq!(
        simple["Body"]["Text"]["Data"],
        "Report <order_update>\nready\n\nUsage -> totals & more.\nOpen it in the app.\n\n\
         Open report: https://app.example.test/reports/a1?x=1&y=2\n"
    );
    let html = simple["Body"]["Html"]["Data"].as_str().unwrap();
    assert!(
        html.contains("<h2>Report &lt;order_update&gt;<br>ready</h2>"),
        "{html}"
    );
    assert!(
        html.contains("Usage -&gt; totals &amp; more.<br>Open it in the app."),
        "{html}"
    );
    assert!(
        html.contains(
            r#"<a href="https://app.example.test/reports/a1?x=1&amp;y=2">Open report</a>"#
        ),
        "{html}"
    );
}

#[tokio::test]
async fn rejected_message_is_permanent() {
    let server = MockServer::start().await;
    reply_with(&server, ses_error(400, "MessageRejected")).await;
    let err = ses(&server, Duration::from_secs(5))
        .send(&to(), &notification())
        .await
        .unwrap_err();
    assert!(!err.is_retryable(), "{err:?}");
}

#[tokio::test]
async fn throttling_and_server_errors_are_retryable() {
    for (status, code) in [(429, "TooManyRequestsException"), (500, "InternalFailure")] {
        let server = MockServer::start().await;
        reply_with(&server, ses_error(status, code)).await;
        let err = ses(&server, Duration::from_secs(5))
            .send(&to(), &notification())
            .await
            .unwrap_err();
        assert!(err.is_retryable(), "{code}: {err:?}");
    }
}

#[tokio::test]
async fn timeout_is_retryable() {
    let server = MockServer::start().await;
    reply_with(
        &server,
        ResponseTemplate::new(200)
            .set_body_json(json!({"MessageId": "m-1"}))
            .set_delay(Duration::from_millis(500)),
    )
    .await;
    let err = ses(&server, Duration::from_millis(50))
        .send(&to(), &notification())
        .await
        .unwrap_err();
    assert!(err.is_retryable(), "{err:?}");
}
