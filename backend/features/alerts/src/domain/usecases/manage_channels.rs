//! Channel settings (ticket 25): list, add, change, remove, send a test.
//!
//! Rules:
//! - The owner email Channel always exists, first in the list. Only its
//!   routing and language change; it is never removed.
//! - Added Channels: Slack / Discord (incoming webhook URL on the
//!   Channel's own host, a secret: shown masked), Telegram (a chat linked
//!   with a one-time code), email (one recipient each), Action Webhook
//!   (any public HTTPS URL, a secret; its own signing secret, generated
//!   here, shown once, kept when the URL changes, replaced by
//!   [`rotate_signing_secret`]). At most
//!   [`MAX_CHANNELS`] per Workspace, owner email included.
//! - Routing: every Alert type (`alert_types: None`, also later types) or
//!   a chosen list (empty = paused). Language: one of the launch locales
//!   or none (recipient's language, else English).
//! - 'Send test' sends one short message now, at most once per
//!   [`TEST_COOLDOWN_SECS`] per Channel. It never touches the outbox.

use crate::domain::entities::alert::AlertKind;
use crate::domain::entities::channel::{
    Address, CHANNEL_LOCALES, Channel, ChannelKind, ChannelSettings, OWNER_EMAIL,
};
use crate::domain::entities::delivery::SendOutcome;
use crate::domain::entities::telegram_link::{LinkState, valid_code};
use crate::domain::repositories::{
    AlertSender, ChannelDirectory, ChannelRepository, ChannelTexts, SecretGenerator, StoreError,
    TelegramLinks, WebhookUrls,
};

pub const MAX_CHANNELS: usize = 20;
pub const NAME_MAX: usize = 60;
pub const TEST_COOLDOWN_SECS: i64 = 30;

#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    #[error("invalid channel name")]
    InvalidName,
    #[error("invalid locale")]
    InvalidLocale,
    #[error("invalid alert type")]
    InvalidAlertType,
    #[error("invalid email")]
    InvalidEmail,
    #[error("invalid webhook url")]
    InvalidWebhookUrl,
    /// The target does not fit the kind (or is missing).
    #[error("invalid channel")]
    InvalidChannel,
    #[error("telegram unavailable")]
    TelegramUnavailable,
    #[error("telegram link pending")]
    TelegramLinkPending,
    #[error("telegram link not found")]
    TelegramLinkNotFound,
    #[error("channel limit reached")]
    LimitReached,
    #[error("channel not found")]
    NotFound,
    /// Owner email: only routing and language change.
    #[error("channel not editable")]
    NotEditable,
    #[error("channel not removable")]
    NotRemovable,
    #[error("test cooldown")]
    TestCooldown,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl ChannelError {
    /// Stable API error code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName => "invalid_channel_name",
            Self::InvalidLocale => "invalid_locale",
            Self::InvalidAlertType => "invalid_alert_type",
            Self::InvalidEmail => "invalid_email",
            Self::InvalidWebhookUrl => "invalid_webhook_url",
            Self::InvalidChannel => "invalid_channel",
            Self::TelegramUnavailable => "telegram_unavailable",
            Self::TelegramLinkPending => "telegram_link_pending",
            Self::TelegramLinkNotFound => "telegram_link_not_found",
            Self::LimitReached => "channel_limit_reached",
            Self::NotFound => "channel_not_found",
            Self::NotEditable => "channel_not_editable",
            Self::NotRemovable => "channel_not_removable",
            Self::TestCooldown => "channel_test_cooldown",
            Self::Store(_) => "internal",
        }
    }
}

/// Where a new or changed Channel sends.
#[derive(Clone, PartialEq, Eq)]
pub enum TargetInput {
    Email(String),
    /// Slack or Discord incoming webhook URL, or the Action Webhook's
    /// endpoint (a secret).
    WebhookUrl(String),
    /// Code of a finished Telegram link.
    TelegramLink(String),
}

impl std::fmt::Debug for TargetInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Email(e) => write!(f, "Email({e})"),
            Self::WebhookUrl(_) => f.write_str("WebhookUrl(***)"),
            Self::TelegramLink(c) => write!(f, "TelegramLink({c})"),
        }
    }
}

/// A change; `None` = keep. `locale: Some(None)` clears the override;
/// `alert_types: Some(None)` = every type.
#[derive(Debug, Clone, Default)]
pub struct ChannelPatch {
    pub name: Option<String>,
    pub locale: Option<Option<String>>,
    pub alert_types: Option<Option<Vec<String>>>,
    pub target: Option<TargetInput>,
}

pub struct ChannelDeps<'a> {
    pub repo: &'a dyn ChannelRepository,
    pub urls: &'a dyn WebhookUrls,
    pub telegram: &'a dyn TelegramLinks,
    pub secrets: &'a dyn SecretGenerator,
}

/// Every Channel of the Workspace: owner email first (stored or default),
/// then the added ones, oldest first. `chat` false: the owner email only
/// (flag `alert_channels` off).
pub async fn list_channels(
    repo: &dyn ChannelRepository,
    workspace_id: &str,
    chat: bool,
) -> Result<Vec<ChannelSettings>, StoreError> {
    let mut stored = repo.list(workspace_id).await?;
    stored.sort_by(|a, b| (a.created_at, &a.channel.id).cmp(&(b.created_at, &b.channel.id)));
    let owner = stored
        .iter()
        .position(|s| s.channel.is_owner_email())
        .map(|i| stored.remove(i))
        .unwrap_or_else(|| ChannelSettings::owner_default(workspace_id));
    let mut out = vec![owner];
    if chat {
        out.extend(stored);
    }
    Ok(out)
}

fn clean_name(name: &str) -> Result<String, ChannelError> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > NAME_MAX || n.chars().any(char::is_control) {
        return Err(ChannelError::InvalidName);
    }
    Ok(n.to_owned())
}

fn clean_locale(locale: Option<String>) -> Result<Option<String>, ChannelError> {
    match locale.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(tag) => CHANNEL_LOCALES
            .iter()
            .find(|l| l.eq_ignore_ascii_case(tag))
            .map(|l| Some((*l).to_owned()))
            .ok_or(ChannelError::InvalidLocale),
    }
}

fn clean_types(types: Option<Vec<String>>) -> Result<Option<Vec<AlertKind>>, ChannelError> {
    let Some(types) = types else {
        return Ok(None);
    };
    let mut out: Vec<AlertKind> = Vec::new();
    for t in types {
        let k = AlertKind::parse(t.trim()).ok_or(ChannelError::InvalidAlertType)?;
        if !out.contains(&k) {
            out.push(k);
        }
    }
    Ok(Some(out))
}

/// A plain address check: one `@`, a dotted domain, no spaces; <= 254.
pub fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 254
        && !local.is_empty()
        && local.len() <= 64
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
        && !domain.contains('@')
        && email
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '<' | '>' | ',' | ';' | '"'))
}

/// Address (+ Telegram chat title) for `kind`; `Some(code)` when a
/// Telegram link code was used (to consume after saving). `current`: the
/// address before the change (an Action Webhook keeps its signing secret).
async fn resolve_target(
    deps: &ChannelDeps<'_>,
    workspace_id: &str,
    kind: ChannelKind,
    target: TargetInput,
    current: Option<&Address>,
    now: i64,
) -> Result<(Address, Option<String>, Option<String>), ChannelError> {
    match (kind, target) {
        (ChannelKind::ActionWebhook, TargetInput::WebhookUrl(url)) => {
            let url = url.trim().to_owned();
            if !deps.urls.allowed(kind, &url) {
                return Err(ChannelError::InvalidWebhookUrl);
            }
            let signing_secret = match current {
                Some(Address::ActionWebhook { signing_secret, .. }) => signing_secret.clone(),
                _ => deps.secrets.signing_secret(),
            };
            Ok((
                Address::ActionWebhook {
                    url,
                    signing_secret,
                },
                None,
                None,
            ))
        }
        (ChannelKind::Email, TargetInput::Email(e)) => {
            let e = e.trim().to_ascii_lowercase();
            if !valid_email(&e) {
                return Err(ChannelError::InvalidEmail);
            }
            Ok((Address::Email { to: e }, None, None))
        }
        (ChannelKind::Slack | ChannelKind::Discord, TargetInput::WebhookUrl(url)) => {
            let url = url.trim().to_owned();
            if !deps.urls.allowed(kind, &url) {
                return Err(ChannelError::InvalidWebhookUrl);
            }
            let address = if kind == ChannelKind::Slack {
                Address::Slack { webhook_url: url }
            } else {
                Address::Discord { webhook_url: url }
            };
            Ok((address, None, None))
        }
        (ChannelKind::Telegram, TargetInput::TelegramLink(code)) => {
            if !deps.telegram.available() {
                return Err(ChannelError::TelegramUnavailable);
            }
            if !valid_code(&code) {
                return Err(ChannelError::TelegramLinkNotFound);
            }
            match deps.telegram.check(workspace_id, &code, now).await? {
                LinkState::Linked {
                    chat_id,
                    chat_title,
                } => Ok((Address::Telegram { chat_id }, Some(chat_title), Some(code))),
                LinkState::Pending => Err(ChannelError::TelegramLinkPending),
                LinkState::NotFound => Err(ChannelError::TelegramLinkNotFound),
            }
        }
        _ => Err(ChannelError::InvalidChannel),
    }
}

/// Adds a Channel.
pub async fn create_channel(
    deps: &ChannelDeps<'_>,
    workspace_id: &str,
    kind: ChannelKind,
    patch: ChannelPatch,
    channel_id: &str,
    now: i64,
) -> Result<ChannelSettings, ChannelError> {
    let name = clean_name(patch.name.as_deref().unwrap_or_default())?;
    let locale = clean_locale(patch.locale.flatten())?;
    let alert_types = clean_types(patch.alert_types.flatten())?;
    let target = patch.target.ok_or(ChannelError::InvalidChannel)?;
    if kind == ChannelKind::Telegram && !deps.telegram.available() {
        return Err(ChannelError::TelegramUnavailable);
    }
    let stored = deps.repo.list(workspace_id).await?;
    let count = 1 + stored
        .iter()
        .filter(|s| !s.channel.is_owner_email())
        .count();
    if count >= MAX_CHANNELS {
        return Err(ChannelError::LimitReached);
    }
    let (address, chat_title, code) =
        resolve_target(deps, workspace_id, kind, target, None, now).await?;
    let settings = ChannelSettings {
        workspace_id: workspace_id.to_owned(),
        channel: Channel {
            id: channel_id.to_owned(),
            kind,
            locale,
            alert_types,
        },
        name,
        address: Some(address),
        chat_title,
        created_at: now,
        updated_at: now,
    };
    deps.repo.save(&settings, None).await?;
    if let Some(code) = code {
        deps.telegram.consume(&code).await;
    }
    Ok(settings)
}

/// Changes a Channel (the owner email: routing and language only).
pub async fn update_channel(
    deps: &ChannelDeps<'_>,
    workspace_id: &str,
    channel_id: &str,
    patch: ChannelPatch,
    now: i64,
) -> Result<ChannelSettings, ChannelError> {
    let (mut s, rev) = match deps.repo.get(workspace_id, channel_id).await? {
        Some(stored) => (stored.item, Some(stored.rev)),
        None if channel_id == OWNER_EMAIL => {
            let mut s = ChannelSettings::owner_default(workspace_id);
            s.created_at = now;
            (s, None)
        }
        None => return Err(ChannelError::NotFound),
    };
    let owner = s.channel.is_owner_email();
    if owner && (patch.name.is_some() || patch.target.is_some()) {
        return Err(ChannelError::NotEditable);
    }
    if let Some(name) = patch.name {
        s.name = clean_name(&name)?;
    }
    if let Some(locale) = patch.locale {
        s.channel.locale = clean_locale(locale)?;
    }
    if let Some(types) = patch.alert_types {
        s.channel.alert_types = clean_types(types)?;
    }
    let mut code = None;
    if let Some(target) = patch.target {
        let (address, chat_title, c) = resolve_target(
            deps,
            workspace_id,
            s.channel.kind,
            target,
            s.address.as_ref(),
            now,
        )
        .await?;
        s.address = Some(address);
        s.chat_title = chat_title;
        code = c;
    }
    s.updated_at = now;
    deps.repo.save(&s, rev.as_ref()).await?;
    if let Some(code) = code {
        deps.telegram.consume(&code).await;
    }
    Ok(s)
}

/// A new signing secret for an Action Webhook, in effect at once (the old
/// one stops working). Returns the Channel with the new secret (shown once).
pub async fn rotate_signing_secret(
    deps: &ChannelDeps<'_>,
    workspace_id: &str,
    channel_id: &str,
    now: i64,
) -> Result<ChannelSettings, ChannelError> {
    if channel_id == OWNER_EMAIL {
        return Err(ChannelError::NotEditable);
    }
    let Some(stored) = deps.repo.get(workspace_id, channel_id).await? else {
        return Err(ChannelError::NotFound);
    };
    let mut s = stored.item;
    let Some(Address::ActionWebhook { url, .. }) = s.address.take() else {
        return Err(ChannelError::NotEditable);
    };
    s.address = Some(Address::ActionWebhook {
        url,
        signing_secret: deps.secrets.signing_secret(),
    });
    s.updated_at = now;
    deps.repo.save(&s, Some(&stored.rev)).await?;
    Ok(s)
}

pub async fn delete_channel(
    repo: &dyn ChannelRepository,
    workspace_id: &str,
    channel_id: &str,
) -> Result<(), ChannelError> {
    if channel_id == OWNER_EMAIL {
        return Err(ChannelError::NotRemovable);
    }
    if repo.get(workspace_id, channel_id).await?.is_none() {
        return Err(ChannelError::NotFound);
    }
    repo.delete(workspace_id, channel_id).await?;
    Ok(())
}

pub struct TestDeps<'a> {
    pub repo: &'a dyn ChannelRepository,
    pub channels: &'a dyn ChannelDirectory,
    pub texts: &'a dyn ChannelTexts,
    pub sender: &'a dyn AlertSender,
}

/// Sends the test message to one Channel now, in its language.
pub async fn send_test(
    deps: &TestDeps<'_>,
    workspace_id: &str,
    channel_id: &str,
    name: &str,
    now: i64,
) -> Result<SendOutcome, ChannelError> {
    let Some(resolved) = deps.channels.resolve(workspace_id, channel_id).await? else {
        return Err(ChannelError::NotFound);
    };
    if !deps
        .repo
        .claim_test(workspace_id, channel_id, now, TEST_COOLDOWN_SECS)
        .await?
    {
        return Err(ChannelError::TestCooldown);
    }
    let message = deps.texts.test_message(resolved.locale(), name);
    Ok(deps.sender.send(&resolved.address, &message).await)
}
