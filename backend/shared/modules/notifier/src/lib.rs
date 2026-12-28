//! Sends a rendered (already localized) notification to one Channel destination.
//!
//! One trait, [`Notifier`]; impls behind cargo features:
//! `slack` ([`SlackWebhook`]), `discord` ([`DiscordWebhook`]),
//! `telegram` ([`TelegramBot`]), `ses` ([`SesEmail`]), `action_webhook`
//! ([`ActionWebhook`]: a signed JSON POST to a customer URL), `memory`
//! ([`RecordingNotifier`], fake for Seam-1 tests). [`Dispatcher`] routes a
//! [`Destination`] to the right impl, so features hold one `Arc<dyn Notifier>`.
//!
//! Every send returns `Ok(())` (delivered) or a [`DeliveryError`] that says
//! whether a retry can help. The outbox retries only `Retryable`.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

#[cfg(feature = "http")]
mod http;
#[cfg(feature = "http")]
pub use http::check_webhook_url;
mod text;

#[cfg(feature = "action_webhook")]
mod action_webhook;
#[cfg(feature = "discord")]
mod discord;
#[cfg(feature = "memory")]
mod memory;
#[cfg(feature = "ses")]
mod ses;
#[cfg(feature = "slack")]
mod slack;
#[cfg(feature = "telegram")]
mod telegram;

#[cfg(feature = "action_webhook")]
pub use action_webhook::{ActionWebhook, MAX_BODY_BYTES};
#[cfg(feature = "discord")]
pub use discord::DiscordWebhook;
#[cfg(feature = "memory")]
pub use memory::RecordingNotifier;
#[cfg(feature = "ses")]
pub use ses::SesEmail;
#[cfg(feature = "slack")]
pub use slack::SlackWebhook;
#[cfg(feature = "telegram")]
pub use telegram::{ChatMessage, TelegramBot, Updates};

/// How urgent a notification is. Drives color (Slack, Discord) only; the
/// words are already in title/body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    /// RGB color, e.g. for the Discord embed and the Slack side bar.
    pub fn rgb(self) -> u32 {
        match self {
            Severity::Info => 0x3B82F6,
            Severity::Warning => 0xF59E0B,
            Severity::Critical => 0xDC2626,
        }
    }
}

/// A labelled URL (e.g. deep link to the Alert, Playbook, Lint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// A rendered message: plain text, already localized. Each impl escapes and
/// formats it for its Channel (Slack mrkdwn, Discord embed, Telegram HTML,
/// email text + HTML). Do not put markup in these fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub severity: Severity,
    pub links: Vec<Link>,
}

/// A string that must never be logged (webhook URLs carry their token).
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Where one Channel delivers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// Slack incoming webhook URL.
    Slack { webhook_url: Secret },
    /// Discord webhook URL.
    Discord { webhook_url: Secret },
    /// Telegram chat id (or `@channel`); the bot token is config of [`TelegramBot`].
    Telegram { chat_id: String },
    /// One email recipient.
    Email { to: String },
    /// A customer's HTTPS endpoint (Action Webhook). The feature builds and
    /// signs the JSON `body` (its schema is the feature's contract) and
    /// passes the extra `headers` (signature, timestamp, ...); the
    /// [`Notification`] is not used for this kind.
    ActionWebhook {
        url: Secret,
        body: String,
        headers: Vec<(String, String)>,
    },
}

impl Destination {
    pub fn kind(&self) -> ChannelKind {
        match self {
            Destination::Slack { .. } => ChannelKind::Slack,
            Destination::Discord { .. } => ChannelKind::Discord,
            Destination::Telegram { .. } => ChannelKind::Telegram,
            Destination::Email { .. } => ChannelKind::Email,
            Destination::ActionWebhook { .. } => ChannelKind::ActionWebhook,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelKind {
    Slack,
    Discord,
    Telegram,
    Email,
    ActionWebhook,
}

/// Why a notification was not delivered. Reasons never contain secrets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryError {
    /// Rate limit, server error, timeout or network error: try again later
    /// (after `retry_after` when the Channel said so).
    #[error("retryable delivery failure: {reason}")]
    Retryable {
        reason: String,
        retry_after: Option<Duration>,
    },
    /// The request itself is wrong (bad webhook, unknown chat, rejected
    /// address...). Retrying will not help; show the Channel as failed.
    #[error("permanent delivery failure: {reason}")]
    Permanent { reason: String },
}

impl DeliveryError {
    pub fn retryable(reason: impl Into<String>) -> Self {
        Self::Retryable {
            reason: reason.into(),
            retry_after: None,
        }
    }

    pub fn permanent(reason: impl Into<String>) -> Self {
        Self::Permanent {
            reason: reason.into(),
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Retryable { .. })
    }

    pub(crate) fn wrong_destination(expected: ChannelKind, got: &Destination) -> Self {
        Self::permanent(format!(
            "{expected:?} notifier cannot send to a {:?} destination",
            got.kind()
        ))
    }
}

#[async_trait]
pub trait Notifier: Send + Sync {
    /// Sends one notification. `Ok(())` = the Channel accepted it.
    async fn send(
        &self,
        to: &Destination,
        notification: &Notification,
    ) -> Result<(), DeliveryError>;
}

/// Routes each [`Destination`] to the notifier for its [`ChannelKind`].
/// A kind with no notifier configured fails permanently.
#[derive(Default, Clone)]
pub struct Dispatcher {
    routes: Vec<(ChannelKind, Arc<dyn Notifier>)>,
}

impl Dispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn route(mut self, kind: ChannelKind, notifier: Arc<dyn Notifier>) -> Self {
        self.routes.retain(|(k, _)| *k != kind);
        self.routes.push((kind, notifier));
        self
    }
}

#[async_trait]
impl Notifier for Dispatcher {
    async fn send(
        &self,
        to: &Destination,
        notification: &Notification,
    ) -> Result<(), DeliveryError> {
        let kind = to.kind();
        match self.routes.iter().find(|(k, _)| *k == kind) {
            Some((_, notifier)) => notifier.send(to, notification).await,
            None => Err(DeliveryError::permanent(format!(
                "no notifier configured for {kind:?}"
            ))),
        }
    }
}
