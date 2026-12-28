//! Channels: where Alerts are delivered. Ticket 23 has one implicit
//! Channel per Workspace, email to the owner ([`OWNER_EMAIL`]). Ticket 25
//! adds stored Channels (Slack, Discord, Telegram, more email recipients),
//! routing per Alert type ([`route`]) and per-Channel language: they plug
//! in behind `ChannelDirectory` without changing the outbox.

use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::Alert;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Email,
    Slack,
    Discord,
    Telegram,
}

impl ChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Slack => "slack",
            Self::Discord => "discord",
            Self::Telegram => "telegram",
        }
    }
}

/// Channel id of the implicit owner email Channel.
pub const OWNER_EMAIL: &str = "owner-email";

/// A Channel of a Workspace, as routing sees it (no address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub kind: ChannelKind,
    /// Language override (BCP 47 tag); `None` = the recipient's language.
    pub locale: Option<String>,
}

impl Channel {
    pub fn owner_email() -> Self {
        Channel {
            id: OWNER_EMAIL.to_owned(),
            kind: ChannelKind::Email,
            locale: None,
        }
    }
}

/// Where a delivery goes, resolved at send time (so a changed address or
/// a removed Channel counts, and outbox rows hold no secrets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    Email { to: String },
}

impl Address {
    pub fn kind(&self) -> ChannelKind {
        match self {
            Address::Email { .. } => ChannelKind::Email,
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

/// Channels an Alert goes to. Ticket 23: every Channel (only the owner
/// email exists); ticket 25 filters by routing rules per Alert type.
/// Whether it is sent at all is decided before, by the Workspace's Alert
/// Thresholds (`threshold::delivers`).
pub fn route(_alert: &Alert, channels: &[Channel]) -> Vec<Channel> {
    channels.to_vec()
}
