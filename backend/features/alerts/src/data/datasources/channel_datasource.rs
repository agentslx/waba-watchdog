//! Channel tables (ticket 25).
//!
//! - `alert_channel`: key `<workspace>` / `<channel id>`. Slack / Discord
//!   webhook URLs are sealed (`infra-cipher`, AAD = workspace, channel,
//!   `webhook_url`), so are the Action Webhook endpoint (same field) and
//!   its signing secret (AAD field `signing_secret`); email and Telegram
//!   chat id are plain. Kept until the
//!   Channel is removed.
//! - `alert_channel_test`: 'send test' cooldown marker, key `<workspace>` /
//!   `<channel id>`, expires after the cooldown.
//! - `alert_telegram_link`: one-time Telegram link code, global key
//!   `<code>` (found by the code a chat sends), 30 minutes.
//! - `alert_telegram_offset`: the product bot's `getUpdates` offset, one
//!   global item.

use infra_cipher::Sealed;
use infra_db::{Entity, Key};
use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::AlertKind;
use crate::domain::entities::channel::ChannelKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelRow {
    pub workspace_id: String,
    pub channel_id: String,
    pub kind: ChannelKind,
    pub name: String,
    pub locale: Option<String>,
    /// `None` = every Alert type.
    pub alert_types: Option<Vec<AlertKind>>,
    pub email: Option<String>,
    /// Slack / Discord webhook URL or Action Webhook endpoint, sealed.
    pub webhook_url: Option<Sealed>,
    /// Action Webhook signing secret, sealed.
    #[serde(default)]
    pub signing_secret: Option<Sealed>,
    pub chat_id: Option<String>,
    pub chat_title: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl ChannelRow {
    pub fn key_of(workspace_id: &str, channel_id: &str) -> Key {
        Key::new(workspace_id, channel_id)
    }
}

impl Entity for ChannelRow {
    const TABLE: &'static str = "alert_channel";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.channel_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelTestRow {
    pub workspace_id: String,
    pub channel_id: String,
    pub until: i64,
}

impl Entity for ChannelTestRow {
    const TABLE: &'static str = "alert_channel_test";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.channel_id)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.until)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramLinkRow {
    pub code: String,
    pub workspace_id: String,
    pub expires_at: i64,
    /// Set once a chat sent the code.
    pub chat_id: Option<String>,
    pub chat_title: Option<String>,
}

impl TelegramLinkRow {
    pub fn key_of(code: &str) -> Key {
        Key::single(code)
    }
}

impl Entity for TelegramLinkRow {
    const TABLE: &'static str = "alert_telegram_link";

    fn key(&self) -> Key {
        Self::key_of(&self.code)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramOffsetRow {
    /// Always [`TelegramOffsetRow::ID`].
    pub id: String,
    pub offset: i64,
}

impl TelegramOffsetRow {
    pub const ID: &'static str = "bot";

    pub fn key_of() -> Key {
        Key::single(Self::ID)
    }
}

impl Entity for TelegramOffsetRow {
    const TABLE: &'static str = "alert_telegram_offset";

    fn key(&self) -> Key {
        Self::key_of()
    }
}
