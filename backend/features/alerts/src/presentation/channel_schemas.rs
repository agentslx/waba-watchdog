//! Wire types of the Channel routes (ticket 25).

use serde::{Deserialize, Deserializer, Serialize};

use crate::domain::entities::channel::ChannelSettings;

/// `Some(None)` for an explicit `null`, `None` when the field is absent.
fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateChannelBody {
    /// `email` | `slack` | `discord` | `telegram` | `action_webhook`
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub locale: Option<String>,
    /// Absent or null = every Alert type.
    #[serde(default)]
    pub alert_types: Option<Vec<String>>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    /// Code of a finished Telegram link.
    #[serde(default)]
    pub telegram_link: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchChannelBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub locale: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    pub alert_types: Option<Option<Vec<String>>>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub telegram_link: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ChannelJson {
    pub id: String,
    /// `email` | `slack` | `discord` | `telegram` | `action_webhook`
    pub kind: &'static str,
    /// The owner email Channel (always there, not removable).
    pub owner: bool,
    /// Empty for the owner email Channel.
    pub name: String,
    /// Email address, Telegram chat title, or masked webhook URL
    /// (`hooks.slack.com/…abcd`, also the Action Webhook endpoint). Owner
    /// email: the owner's address.
    pub target: Option<String>,
    pub locale: Option<String>,
    /// `null` = every Alert type.
    pub alert_types: Option<Vec<&'static str>>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl ChannelJson {
    pub fn new(s: &ChannelSettings, owner_address: Option<String>) -> Self {
        let owner = s.channel.is_owner_email();
        ChannelJson {
            id: s.channel.id.clone(),
            kind: s.channel.kind.as_str(),
            owner,
            name: s.name.clone(),
            target: if owner {
                owner_address
            } else {
                s.masked_target()
            },
            locale: s.channel.locale.clone(),
            alert_types: s
                .channel
                .alert_types
                .as_ref()
                .map(|t| t.iter().map(|k| k.as_str()).collect()),
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TelegramJson {
    /// The product bot is configured.
    pub available: bool,
}

#[derive(Debug, Serialize)]
pub struct ChannelListJson {
    pub channels: Vec<ChannelJson>,
    pub telegram: TelegramJson,
    /// Most Channels per Workspace (owner email included).
    pub max: usize,
}

#[derive(Debug, Serialize)]
pub struct ChannelOneJson {
    pub channel: ChannelJson,
    /// Action Webhook only, and only when it was just made (create,
    /// rotate): the signing secret, shown once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signing_secret: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TestJson {
    /// `delivered` | `failed`
    pub status: &'static str,
    pub retryable: bool,
    /// Why it failed (from the Channel; never an address or token).
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LinkJson {
    pub code: String,
    /// Opens a private chat with the bot.
    pub chat_url: String,
    /// Adds the bot to a group.
    pub group_url: String,
    pub expires_at: i64,
}

#[derive(Debug, Serialize)]
pub struct LinkCheckJson {
    /// `pending` | `linked`
    pub status: &'static str,
    pub chat_title: Option<String>,
}
