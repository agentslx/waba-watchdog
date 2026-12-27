//! Telegram bot `sendMessage` (<https://core.telegram.org/bots/api#sendmessage>).
//!
//! One bot token (config, a secret: it is part of the URL path) serves every
//! Workspace; each Channel holds only its chat id. Text uses `parse_mode=HTML`,
//! which needs only `&`, `<`, `>` (and `"` in attributes) escaped.

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{Value, json};

use crate::http::{self, Failure};
use crate::text::{escape_angle, escape_html, truncate};
use crate::{ChannelKind, DeliveryError, Destination, Notification, Notifier, Secret};

const API_BASE: &str = "https://api.telegram.org";
// Telegram limit is 4096 chars after entity parsing; keep room for title + links.
const BODY_MAX: usize = 3000;

pub struct TelegramBot {
    client: Client,
    token: Secret,
    api_base: String,
}

impl TelegramBot {
    pub fn new(client: Client, bot_token: Secret) -> Self {
        Self {
            client,
            token: bot_token,
            api_base: API_BASE.to_owned(),
        }
    }

    /// Points at another Bot API server (tests, local Bot API server).
    pub fn with_api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into().trim_end_matches('/').to_owned();
        self
    }
}

#[async_trait]
impl Notifier for TelegramBot {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        let Destination::Telegram { chat_id } = to else {
            return Err(DeliveryError::wrong_destination(ChannelKind::Telegram, to));
        };
        let url = format!("{}/bot{}/sendMessage", self.api_base, self.token.expose());
        let payload = json!({
            "chat_id": chat_id,
            "text": html(n),
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
        });
        http::post_json(&self.client, &url, &payload, classify).await?;
        Ok(())
    }
}

fn html(n: &Notification) -> String {
    let mut text = format!(
        "<b>{}</b>\n\n{}",
        escape_angle(&n.title),
        escape_angle(&truncate(&n.body, BODY_MAX))
    );
    if !n.links.is_empty() {
        text.push('\n');
    }
    for link in &n.links {
        text.push_str(&format!(
            "\n<a href=\"{}\">{}</a>",
            escape_html(&link.url),
            escape_html(&link.label)
        ));
    }
    text
}

/// Telegram errors: `{"ok":false,"description":..,"parameters":{"retry_after":N}}`.
fn classify(failure: &Failure) -> Option<DeliveryError> {
    let body: Value = serde_json::from_str(&failure.body).ok()?;
    let reason = body["description"].as_str()?.to_owned();
    Some(match http::by_status(failure) {
        DeliveryError::Retryable { retry_after, .. } => DeliveryError::Retryable {
            reason,
            retry_after: body["parameters"]["retry_after"]
                .as_f64()
                .and_then(http::seconds)
                .or(retry_after),
        },
        DeliveryError::Permanent { .. } => DeliveryError::Permanent { reason },
    })
}
