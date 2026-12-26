//! Slack incoming webhook (<https://api.slack.com/messaging/webhooks>).
//!
//! Message = one attachment (severity color bar) holding blocks: header
//! (title), section (body, mrkdwn with `&<>` escaped), actions (one URL button
//! per link). Top-level `text` is the notification fallback.

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{Value, json};

use crate::text::{escape_angle, truncate};
use crate::{ChannelKind, DeliveryError, Destination, Notification, Notifier, http};

// Slack limits: header 150 chars, section 3000, button label 75, 25 elements.
const HEADER_MAX: usize = 150;
const SECTION_MAX: usize = 3000;
const BUTTON_MAX: usize = 75;
const BUTTONS_MAX: usize = 5;

pub struct SlackWebhook {
    client: Client,
}

impl SlackWebhook {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl Notifier for SlackWebhook {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        let Destination::Slack { webhook_url } = to else {
            return Err(DeliveryError::wrong_destination(ChannelKind::Slack, to));
        };
        http::post_json(&self.client, webhook_url.expose(), &payload(n), |_| None).await?;
        Ok(())
    }
}

fn payload(n: &Notification) -> Value {
    let mut blocks = vec![
        json!({"type": "header", "text": {"type": "plain_text", "text": truncate(&n.title, HEADER_MAX)}}),
        json!({"type": "section", "text": {"type": "mrkdwn", "text": truncate(&escape_angle(&n.body), SECTION_MAX)}}),
    ];
    if !n.links.is_empty() {
        let buttons: Vec<Value> = n
            .links
            .iter()
            .take(BUTTONS_MAX)
            .map(|link| {
                json!({
                    "type": "button",
                    "text": {"type": "plain_text", "text": truncate(&link.label, BUTTON_MAX)},
                    "url": link.url,
                })
            })
            .collect();
        blocks.push(json!({"type": "actions", "elements": buttons}));
    }
    json!({
        "text": escape_angle(&n.title),
        "attachments": [{"color": format!("#{:06X}", n.severity.rgb()), "blocks": blocks}],
        "unfurl_links": false,
    })
}
