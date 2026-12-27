//! Discord webhook (<https://discord.com/developers/docs/resources/webhook>).
//!
//! Message = one embed: title, description (body + masked links), severity
//! color. Markdown in the text is escaped; `allowed_mentions` is empty so a
//! body containing `@everyone` never pings anyone.

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{Value, json};

use crate::text::truncate;
use crate::{ChannelKind, DeliveryError, Destination, Notification, Notifier, http};

// Discord limits: embed title 256 chars, description 4096.
const TITLE_MAX: usize = 256;
const DESCRIPTION_MAX: usize = 4096;

pub struct DiscordWebhook {
    client: Client,
    urls: http::UrlPolicy,
}

impl DiscordWebhook {
    /// Sends only to `Discord` webhook addresses ([`crate::check_webhook_url`]).
    pub fn new(client: Client) -> Self {
        Self {
            client,
            urls: http::UrlPolicy::Checked,
        }
    }

    /// Tests and local tools only: post to any URL (e.g. a fake server).
    /// Ignored with `APP_ENV=prod` and on Lambda.
    pub fn with_unchecked_urls(mut self) -> Self {
        self.urls = http::UrlPolicy::Unchecked;
        self
    }
}

#[async_trait]
impl Notifier for DiscordWebhook {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        let Destination::Discord { webhook_url } = to else {
            return Err(DeliveryError::wrong_destination(ChannelKind::Discord, to));
        };
        self.urls
            .check(ChannelKind::Discord, webhook_url.expose())?;
        http::post_json(&self.client, webhook_url.expose(), &payload(n), |_| None).await?;
        Ok(())
    }
}

fn payload(n: &Notification) -> Value {
    let links: Vec<String> = n
        .links
        .iter()
        .map(|l| format!("[{}]({})", escape_markdown(&l.label), escape_url(&l.url)))
        .collect();
    // Links go last and must survive truncation, so cut the body only.
    let links = links.join("\n");
    let room = DESCRIPTION_MAX.saturating_sub(links.chars().count() + 2);
    let mut description = truncate(&escape_markdown(&n.body), room);
    if !links.is_empty() {
        description.push_str("\n\n");
        description.push_str(&links);
    }
    json!({
        "embeds": [{
            "title": truncate(&n.title, TITLE_MAX),
            "description": description,
            "color": n.severity.rgb(),
        }],
        "allowed_mentions": {"parse": []},
    })
}

fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '|' | '[' | ']' | '>') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Parentheses would end the masked link early.
fn escape_url(url: &str) -> String {
    url.replace('(', "%28").replace(')', "%29")
}
