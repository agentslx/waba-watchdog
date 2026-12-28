//! Channels: where Alerts are delivered. Every Workspace has the implicit
//! owner email Channel ([`OWNER_EMAIL`]: the owner's address, never
//! removed); Members add more (ticket 25): Slack and Discord (incoming
//! webhook URL, a secret), Telegram (a chat linked to the product bot),
//! email recipients; ticket 26: Action Webhooks (a signed, advisory JSON
//! POST to the customer's own automation). Each Channel has its own routing (which Alert types it
//! gets, [`route`]) and an optional language override.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::{Alert, AlertKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Email,
    Slack,
    Discord,
    Telegram,
    ActionWebhook,
}

impl ChannelKind {
    pub const ALL: [ChannelKind; 5] = [
        ChannelKind::Email,
        ChannelKind::Slack,
        ChannelKind::Discord,
        ChannelKind::Telegram,
        ChannelKind::ActionWebhook,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Slack => "slack",
            Self::Discord => "discord",
            Self::Telegram => "telegram",
            Self::ActionWebhook => "action_webhook",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Channel id of the implicit owner email Channel.
pub const OWNER_EMAIL: &str = "owner-email";

/// Languages a Channel can be set to (the launch locales).
pub const CHANNEL_LOCALES: [&str; 6] = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];

/// A Channel of a Workspace, as routing sees it (no address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub kind: ChannelKind,
    /// Language override (one of [`CHANNEL_LOCALES`]); `None` = the
    /// recipient's language (owner email), else English.
    pub locale: Option<String>,
    /// Alert types this Channel gets; `None` = every type (also types added
    /// later).
    pub alert_types: Option<Vec<AlertKind>>,
}

impl Channel {
    /// The owner email Channel with default settings.
    pub fn owner_email() -> Self {
        Channel {
            id: OWNER_EMAIL.to_owned(),
            kind: ChannelKind::Email,
            locale: None,
            alert_types: None,
        }
    }

    pub fn receives(&self, kind: AlertKind) -> bool {
        self.alert_types.as_ref().is_none_or(|t| t.contains(&kind))
    }

    pub fn is_owner_email(&self) -> bool {
        self.id == OWNER_EMAIL
    }
}

/// Where a delivery goes, resolved at send time (so a changed address or a
/// removed Channel counts, and outbox rows hold no secrets). `Debug` hides
/// webhook URLs (they carry a token).
#[derive(Clone, PartialEq, Eq)]
pub enum Address {
    Email {
        to: String,
    },
    Slack {
        webhook_url: String,
    },
    Discord {
        webhook_url: String,
    },
    Telegram {
        chat_id: String,
    },
    /// The customer's HTTPS endpoint and the Channel's signing secret
    /// (both secrets).
    ActionWebhook {
        url: String,
        signing_secret: String,
    },
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Email { to } => f.debug_struct("Email").field("to", to).finish(),
            Address::Slack { .. } => f.write_str("Slack { webhook_url: *** }"),
            Address::Discord { .. } => f.write_str("Discord { webhook_url: *** }"),
            Address::Telegram { chat_id } => f
                .debug_struct("Telegram")
                .field("chat_id", chat_id)
                .finish(),
            Address::ActionWebhook { .. } => {
                f.write_str("ActionWebhook { url: ***, signing_secret: *** }")
            }
        }
    }
}

impl Address {
    pub fn kind(&self) -> ChannelKind {
        match self {
            Address::Email { .. } => ChannelKind::Email,
            Address::Slack { .. } => ChannelKind::Slack,
            Address::Discord { .. } => ChannelKind::Discord,
            Address::Telegram { .. } => ChannelKind::Telegram,
            Address::ActionWebhook { .. } => ChannelKind::ActionWebhook,
        }
    }
}

/// A Channel ready to send to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedChannel {
    pub channel: Channel,
    pub address: Address,
    /// The recipient's saved language (email to a user), if any.
    pub recipient_locale: Option<String>,
}

impl ResolvedChannel {
    /// Language of the texts: the Channel's override, else the recipient's
    /// language, else English.
    pub fn locale(&self) -> &str {
        self.channel
            .locale
            .as_deref()
            .or(self.recipient_locale.as_deref())
            .unwrap_or("en")
    }
}

/// Channels an Alert goes to: those whose routing takes its type. Whether
/// it is sent at all is decided before, by the Workspace's Alert Thresholds
/// (`threshold::delivers`).
pub fn route(alert: &Alert, channels: &[Channel]) -> Vec<Channel> {
    channels
        .iter()
        .filter(|c| c.receives(alert.kind))
        .cloned()
        .collect()
}

/// What a Member manages: the Channel, its name and where it sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSettings {
    pub workspace_id: String,
    pub channel: Channel,
    /// Shown in the app (e.g. "#ops-alerts"); 1..=60 chars.
    pub name: String,
    /// `None` for the owner email Channel (the owner's current address).
    pub address: Option<Address>,
    /// Telegram: the linked chat's title (display only).
    pub chat_title: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl ChannelSettings {
    /// The owner email Channel before anyone changed it.
    pub fn owner_default(workspace_id: &str) -> Self {
        ChannelSettings {
            workspace_id: workspace_id.to_owned(),
            channel: Channel::owner_email(),
            name: String::new(),
            address: None,
            chat_title: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    /// The address as the app shows it. Webhook URLs are secrets: only the
    /// host and the last 4 characters.
    pub fn masked_target(&self) -> Option<String> {
        match &self.address {
            None => None,
            Some(Address::Email { to }) => Some(to.clone()),
            Some(
                Address::Slack { webhook_url }
                | Address::Discord { webhook_url }
                | Address::ActionWebhook {
                    url: webhook_url, ..
                },
            ) => Some(mask_webhook_url(webhook_url)),
            Some(Address::Telegram { chat_id }) => {
                Some(self.chat_title.clone().unwrap_or_else(|| chat_id.clone()))
            }
        }
    }
}

/// `https://hooks.slack.com/services/T0/B0/abcd1234` ->
/// `hooks.slack.com/…1234`.
pub fn mask_webhook_url(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or_default();
    let chars: Vec<char> = rest.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    format!("{host}/…{tail}")
}
