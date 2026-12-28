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

/// A text message the bot received (chat linking: `/start <code>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub update_id: i64,
    /// Telegram chat id as text (negative for groups).
    pub chat_id: String,
    /// Group title, else the user's first name or username.
    pub chat_title: String,
    pub text: String,
}

/// One `getUpdates` page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Updates {
    /// Text messages only (other updates are skipped).
    pub messages: Vec<ChatMessage>,
    /// Offset for the next read (last `update_id` + 1): confirms every
    /// update of this page. `None` when the page was empty.
    pub next_offset: Option<i64>,
}

impl TelegramBot {
    /// Reads pending updates (`getUpdates`, short poll, messages only).
    /// Fails while a webhook is set for the bot (permanent).
    pub async fn updates(&self, offset: Option<i64>) -> Result<Updates, DeliveryError> {
        let url = format!("{}/bot{}/getUpdates", self.api_base, self.token.expose());
        let mut payload = json!({"timeout": 0, "limit": 100, "allowed_updates": ["message"]});
        if let Some(o) = offset {
            payload["offset"] = json!(o);
        }
        let body = http::post_json(&self.client, &url, &payload, classify).await?;
        let body: Value = serde_json::from_str(&body)
            .map_err(|_| DeliveryError::retryable("Telegram answer is not JSON"))?;
        let mut out = Updates::default();
        for u in body["result"].as_array().into_iter().flatten() {
            let Some(id) = u["update_id"].as_i64() else {
                continue;
            };
            out.next_offset = Some(out.next_offset.unwrap_or(id + 1).max(id + 1));
            let m = &u["message"];
            let (Some(text), Some(chat_id)) = (m["text"].as_str(), m["chat"]["id"].as_i64()) else {
                continue;
            };
            let chat = &m["chat"];
            let title = ["title", "first_name", "username"]
                .iter()
                .find_map(|k| chat[*k].as_str())
                .unwrap_or_default();
            out.messages.push(ChatMessage {
                update_id: id,
                chat_id: chat_id.to_string(),
                chat_title: title.to_owned(),
                text: text.to_owned(),
            });
        }
        Ok(out)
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
