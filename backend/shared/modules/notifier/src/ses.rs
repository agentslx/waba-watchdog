//! Email through AWS SES v2 `SendEmail` (simple content: subject, text, HTML).

use async_trait::async_trait;
use aws_sdk_sesv2::Client;
use aws_sdk_sesv2::config::http::HttpResponse;
use aws_sdk_sesv2::error::{DisplayErrorContext, SdkError};
use aws_sdk_sesv2::operation::send_email::SendEmailError;
use aws_sdk_sesv2::types::{self, Body, Content, EmailContent, Message};

use crate::text::escape_html;
use crate::{ChannelKind, DeliveryError, Destination, Notification, Notifier};

pub struct SesEmail {
    client: Client,
    from: String,
}

impl SesEmail {
    /// `from`: verified SES identity, e.g. `WABA Watchdog <alerts@example.com>`.
    pub fn new(client: Client, from: impl Into<String>) -> Self {
        Self {
            client,
            from: from.into(),
        }
    }

    /// Client from the default AWS config chain (env, profile, Lambda role).
    pub async fn from_env(from: impl Into<String>) -> Self {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::new(Client::new(&config), from)
    }
}

#[async_trait]
impl Notifier for SesEmail {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        let Destination::Email { to } = to else {
            return Err(DeliveryError::wrong_destination(ChannelKind::Email, to));
        };
        let content = email_content(n).map_err(|e| DeliveryError::permanent(e.to_string()))?;
        self.client
            .send_email()
            .from_email_address(&self.from)
            .destination(types::Destination::builder().to_addresses(to).build())
            .content(content)
            .send()
            .await
            .map_err(classify)?;
        Ok(())
    }
}

fn utf8(data: String) -> Result<Content, aws_sdk_sesv2::error::BuildError> {
    Content::builder().data(data).charset("UTF-8").build()
}

fn email_content(n: &Notification) -> Result<EmailContent, aws_sdk_sesv2::error::BuildError> {
    // No line breaks in the subject (header injection, odd clients).
    let subject = n.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let message = Message::builder()
        .subject(utf8(subject)?)
        .body(
            Body::builder()
                .text(utf8(text(n))?)
                .html(utf8(html(n))?)
                .build(),
        )
        .build();
    Ok(EmailContent::builder().simple(message).build())
}

fn text(n: &Notification) -> String {
    let mut out = format!("{}\n\n{}\n", n.title, n.body);
    if !n.links.is_empty() {
        out.push('\n');
    }
    for link in &n.links {
        out.push_str(&format!("{}: {}\n", link.label, link.url));
    }
    out
}

fn html(n: &Notification) -> String {
    let lines = |s: &str| escape_html(s).replace('\n', "<br>");
    let color = format!("#{:06X}", n.severity.rgb());
    let links: String = n
        .links
        .iter()
        .map(|l| {
            format!(
                "<p><a href=\"{}\">{}</a></p>",
                escape_html(&l.url),
                escape_html(&l.label)
            )
        })
        .collect();
    format!(
        "<!DOCTYPE html><html><body style=\"font-family:-apple-system,Segoe UI,Roboto,sans-serif;line-height:1.5\">\
         <div style=\"border-left:4px solid {color};padding-left:12px\">\
         <h2>{}</h2><p>{}</p>{links}</div></body></html>",
        lines(&n.title),
        lines(&n.body),
    )
}

/// Timeouts, network errors, throttling, sending quota and 5xx -> retryable;
/// other service errors (rejected message, unverified identity...) -> permanent.
fn classify(err: SdkError<SendEmailError, HttpResponse>) -> DeliveryError {
    let retryable = match &err {
        SdkError::TimeoutError(_) | SdkError::DispatchFailure(_) | SdkError::ResponseError(_) => {
            true
        }
        SdkError::ServiceError(service) => {
            let e = service.err();
            let status = service.raw().status().as_u16();
            status == 429
                || status >= 500
                || e.is_too_many_requests_exception()
                || e.is_limit_exceeded_exception()
        }
        _ => false,
    };
    let reason = DisplayErrorContext(&err).to_string();
    if retryable {
        DeliveryError::retryable(reason)
    } else {
        DeliveryError::permanent(reason)
    }
}
