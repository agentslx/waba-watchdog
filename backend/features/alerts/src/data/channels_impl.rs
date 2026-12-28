//! Channel ports (ticket 25): stored Channels (webhook URLs sealed), the
//! Channel directory the outbox reads (owner email from the `workspace`
//! read model + stored Channels), the webhook URL guard and Telegram chat
//! linking through the product bot.

use std::sync::Arc;

use async_trait::async_trait;
use infra_cipher::{Aad, Cipher, Sealed};
use infra_db::Db;
use infra_notifier::TelegramBot;
use workspace::directory::Directory;

use crate::data::datasources::channel_datasource::{
    ChannelRow, ChannelTestRow, TelegramLinkRow, TelegramOffsetRow,
};
use crate::data::repository_impl::{directory_error, rev, storage, version};
use crate::domain::entities::action_webhook::SECRET_PREFIX;
use crate::domain::entities::channel::{
    Address, Channel, ChannelKind, ChannelSettings, OWNER_EMAIL, ResolvedChannel,
};
use crate::domain::entities::telegram_link::{LINK_TTL_SECS, LinkState, TelegramLink, start_code};
use crate::domain::repositories::{
    ChannelDirectory, ChannelRepository, FeatureFlags, Rev, SecretGenerator, StoreError, Stored,
    TelegramLinks, WebhookUrls,
};
use crate::domain::usecases::manage_channels::list_channels;

fn aad(workspace_id: &str, channel_id: &str) -> Aad {
    Aad::new(&[workspace_id, channel_id, "webhook_url"])
}

fn secret_aad(workspace_id: &str, channel_id: &str) -> Aad {
    Aad::new(&[workspace_id, channel_id, "signing_secret"])
}

/// Action Webhook signing secrets: `whsec_` + 32 random bytes as hex
/// (`rand::fill`, OS-seeded CSPRNG).
pub struct RandomSecrets;

impl SecretGenerator for RandomSecrets {
    fn signing_secret(&self) -> String {
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes);
        format!("{SECRET_PREFIX}{}", hex::encode(bytes))
    }
}

#[derive(Clone)]
pub struct DbChannels {
    db: Db,
    cipher: Arc<dyn Cipher>,
}

impl DbChannels {
    pub fn new(db: Db, cipher: Arc<dyn Cipher>) -> Self {
        Self { db, cipher }
    }

    fn to_row(&self, s: &ChannelSettings) -> Result<ChannelRow, StoreError> {
        let mut row = ChannelRow {
            workspace_id: s.workspace_id.clone(),
            channel_id: s.channel.id.clone(),
            kind: s.channel.kind,
            name: s.name.clone(),
            locale: s.channel.locale.clone(),
            alert_types: s.channel.alert_types.clone(),
            email: None,
            webhook_url: None,
            signing_secret: None,
            chat_id: None,
            chat_title: s.chat_title.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at,
        };
        match &s.address {
            None => {}
            Some(Address::Email { to }) => row.email = Some(to.clone()),
            Some(Address::Slack { webhook_url } | Address::Discord { webhook_url }) => {
                let sealed = self
                    .cipher
                    .seal(webhook_url.as_bytes(), &aad(&s.workspace_id, &s.channel.id))
                    .map_err(|e| StoreError::Storage(format!("seal: {e}")))?;
                row.webhook_url = Some(sealed);
            }
            Some(Address::Telegram { chat_id }) => row.chat_id = Some(chat_id.clone()),
            Some(Address::ActionWebhook {
                url,
                signing_secret,
            }) => {
                let seal = |v: &str, aad: &Aad| {
                    self.cipher
                        .seal(v.as_bytes(), aad)
                        .map_err(|e| StoreError::Storage(format!("seal: {e}")))
                };
                row.webhook_url = Some(seal(url, &aad(&s.workspace_id, &s.channel.id))?);
                row.signing_secret = Some(seal(
                    signing_secret,
                    &secret_aad(&s.workspace_id, &s.channel.id),
                )?);
            }
        }
        Ok(row)
    }

    fn read_row(&self, r: ChannelRow) -> Result<ChannelSettings, StoreError> {
        let open = |sealed: Option<&Sealed>, aad: Aad| -> Result<String, StoreError> {
            let sealed =
                sealed.ok_or_else(|| StoreError::Storage("channel without secret".into()))?;
            let plain = self
                .cipher
                .open(sealed, &aad)
                .map_err(|e| StoreError::Storage(format!("open: {e}")))?;
            String::from_utf8(plain).map_err(|_| StoreError::Storage("secret not utf-8".into()))
        };
        let webhook = || open(r.webhook_url.as_ref(), aad(&r.workspace_id, &r.channel_id));
        let address = if r.channel_id == OWNER_EMAIL {
            None
        } else {
            Some(match r.kind {
                ChannelKind::Email => Address::Email {
                    to: r.email.clone().unwrap_or_default(),
                },
                ChannelKind::Slack => Address::Slack {
                    webhook_url: webhook()?,
                },
                ChannelKind::Discord => Address::Discord {
                    webhook_url: webhook()?,
                },
                ChannelKind::Telegram => Address::Telegram {
                    chat_id: r.chat_id.clone().unwrap_or_default(),
                },
                ChannelKind::ActionWebhook => Address::ActionWebhook {
                    url: webhook()?,
                    signing_secret: open(
                        r.signing_secret.as_ref(),
                        secret_aad(&r.workspace_id, &r.channel_id),
                    )?,
                },
            })
        };
        Ok(ChannelSettings {
            workspace_id: r.workspace_id,
            channel: Channel {
                id: r.channel_id,
                kind: r.kind,
                locale: r.locale,
                alert_types: r.alert_types,
            },
            name: r.name,
            address,
            chat_title: r.chat_title,
            created_at: r.created_at,
            updated_at: r.updated_at,
        })
    }
}

#[async_trait]
impl ChannelRepository for DbChannels {
    async fn list(&self, ws: &str) -> Result<Vec<ChannelSettings>, StoreError> {
        let page = self
            .db
            .table::<ChannelRow>()
            .query(infra_db::Query::partition(ws).limit(100))
            .await
            .map_err(storage)?;
        page.items.into_iter().map(|r| self.read_row(r)).collect()
    }

    async fn get(&self, ws: &str, id: &str) -> Result<Option<Stored<ChannelSettings>>, StoreError> {
        let row = self
            .db
            .table::<ChannelRow>()
            .get_versioned(&ChannelRow::key_of(ws, id))
            .await
            .map_err(storage)?;
        row.map(|v| {
            Ok(Stored {
                item: self.read_row(v.item)?,
                rev: rev(v.version),
            })
        })
        .transpose()
    }

    async fn save(&self, s: &ChannelSettings, r: Option<&Rev>) -> Result<(), StoreError> {
        let row = self.to_row(s)?;
        let table = self.db.table::<ChannelRow>();
        match r {
            None => table.put_if_absent(&row).await,
            Some(r) => table.put_if_version(&row, version(r)?).await,
        }
        .map(|_| ())
        .map_err(storage)
    }

    async fn delete(&self, ws: &str, id: &str) -> Result<(), StoreError> {
        self.db
            .table::<ChannelRow>()
            .delete(&ChannelRow::key_of(ws, id))
            .await
            .map_err(storage)
    }

    async fn claim_test(
        &self,
        ws: &str,
        id: &str,
        now: i64,
        secs: i64,
    ) -> Result<bool, StoreError> {
        let row = ChannelTestRow {
            workspace_id: ws.to_owned(),
            channel_id: id.to_owned(),
            until: now + secs,
        };
        let table = self.db.table::<ChannelTestRow>();
        match table.put_if_absent(&row).await {
            Ok(_) => return Ok(true),
            Err(infra_db::Error::ConditionFailed) => {}
            Err(e) => return Err(storage(e)),
        }
        // TTL deletion is lazy in DynamoDB: an ended cooldown may still be
        // there.
        let key = infra_db::Key::new(ws, id);
        match table.get_versioned(&key).await.map_err(storage)? {
            Some(v) if v.item.until <= now => match table.put_if_version(&row, &v.version).await {
                Ok(_) => Ok(true),
                Err(infra_db::Error::ConditionFailed) => Ok(false),
                Err(e) => Err(storage(e)),
            },
            Some(_) => Ok(false),
            None => Ok(table.put_if_absent(&row).await.is_ok()),
        }
    }
}

/// The Channels the outbox routes to and sends to: the owner email (the
/// owner's address and language from the `workspace` read model) and, while
/// flag `alert_channels` is on, the added ones.
#[derive(Clone)]
pub struct WorkspaceChannels {
    repo: Arc<dyn ChannelRepository>,
    directory: Directory,
    flags: Arc<dyn FeatureFlags>,
}

impl WorkspaceChannels {
    pub fn new(db: Db, repo: Arc<dyn ChannelRepository>, flags: Arc<dyn FeatureFlags>) -> Self {
        Self {
            repo,
            directory: Directory::new(db),
            flags,
        }
    }

    async fn chat(&self, ws: &str) -> bool {
        self.flags
            .enabled(shared_entities::flag_catalog::ALERT_CHANNELS, ws)
            .await
    }

    /// Flag `action_webhook`: off = Action Webhook Channels get nothing.
    async fn action_webhooks(&self, ws: &str) -> bool {
        self.flags
            .enabled(shared_entities::flag_catalog::ACTION_WEBHOOK, ws)
            .await
    }

    /// The owner's email and language (`None`: no owner or no email).
    pub async fn owner(&self, ws: &str) -> Result<Option<(String, Option<String>)>, StoreError> {
        let Some(w) = self
            .directory
            .workspace(ws)
            .await
            .map_err(directory_error)?
        else {
            return Ok(None);
        };
        let owner = self
            .directory
            .user(&w.owner_id)
            .await
            .map_err(directory_error)?;
        Ok(owner.map(|o| (o.email, o.language)))
    }
}

#[async_trait]
impl ChannelDirectory for WorkspaceChannels {
    async fn channels(&self, ws: &str) -> Result<Vec<Channel>, StoreError> {
        let chat = self.chat(ws).await;
        let all = list_channels(self.repo.as_ref(), ws, chat).await?;
        let actions = !chat
            || !all
                .iter()
                .any(|s| s.channel.kind == ChannelKind::ActionWebhook)
            || self.action_webhooks(ws).await;
        Ok(all
            .into_iter()
            .map(|s| s.channel)
            .filter(|c| actions || c.kind != ChannelKind::ActionWebhook)
            .collect())
    }

    async fn resolve(&self, ws: &str, id: &str) -> Result<Option<ResolvedChannel>, StoreError> {
        if id == OWNER_EMAIL {
            let channel = match self.repo.get(ws, id).await? {
                Some(s) => s.item.channel,
                None => Channel::owner_email(),
            };
            return Ok(self.owner(ws).await?.map(|(to, lang)| ResolvedChannel {
                channel,
                address: Address::Email { to },
                recipient_locale: lang,
            }));
        }
        if !self.chat(ws).await {
            return Ok(None);
        }
        let Some(stored) = self.repo.get(ws, id).await? else {
            return Ok(None);
        };
        if stored.item.channel.kind == ChannelKind::ActionWebhook && !self.action_webhooks(ws).await
        {
            return Ok(None);
        }
        Ok(Some(stored).and_then(|s| {
            let s = s.item;
            s.address.map(|address| ResolvedChannel {
                channel: s.channel,
                address,
                recipient_locale: None,
            })
        }))
    }
}

/// `infra_notifier::check_webhook_url` (https, the Channel's own host and
/// path). `unchecked` (tests against a fake server) is ignored when
/// deployed.
pub struct NotifierWebhookUrls {
    pub unchecked: bool,
}

impl WebhookUrls for NotifierWebhookUrls {
    fn allowed(&self, kind: ChannelKind, url: &str) -> bool {
        let kind = match kind {
            ChannelKind::Slack => infra_notifier::ChannelKind::Slack,
            ChannelKind::Discord => infra_notifier::ChannelKind::Discord,
            ChannelKind::ActionWebhook => infra_notifier::ChannelKind::ActionWebhook,
            _ => return false,
        };
        if self.unchecked && !infra_env::deployed() {
            return url.starts_with("http://") || url.starts_with("https://");
        }
        infra_notifier::check_webhook_url(kind, url).is_ok()
    }
}

/// The product Telegram bot (`TELEGRAM_BOT_USERNAME` + secret
/// `telegram_bot_token`).
#[derive(Clone)]
pub struct TelegramSetup {
    pub bot: Arc<TelegramBot>,
    /// Without `@`, e.g. `WabaWatchdogBot`.
    pub username: String,
}

/// Chat linking over `getUpdates`: `check` reads the bot's new messages,
/// stores the chat of every `/start <code>` on its link row, then confirms
/// the updates (offset). Several runners at once are fine: a match is
/// written before its update is confirmed.
pub struct BotTelegramLinks {
    db: Db,
    setup: Option<TelegramSetup>,
}

impl BotTelegramLinks {
    pub fn new(db: Db, setup: Option<TelegramSetup>) -> Self {
        Self { db, setup }
    }

    async fn read_updates(&self, bot: &TelegramBot, now: i64) -> Result<(), StoreError> {
        let offsets = self.db.table::<TelegramOffsetRow>();
        let offset = offsets
            .get(&TelegramOffsetRow::key_of())
            .await
            .map_err(storage)?
            .map(|r| r.offset);
        let updates = match bot.updates(offset).await {
            Ok(u) => u,
            Err(e) => {
                // Pending for now; the app asks again.
                tracing::warn!(error = %e, "Telegram getUpdates failed");
                return Ok(());
            }
        };
        let links = self.db.table::<TelegramLinkRow>();
        for m in &updates.messages {
            let Some(code) = start_code(&m.text) else {
                continue;
            };
            let Some(v) = links
                .get_versioned(&TelegramLinkRow::key_of(code))
                .await
                .map_err(storage)?
            else {
                continue;
            };
            if v.item.chat_id.is_some() || v.item.expires_at <= now {
                continue;
            }
            let mut row = v.item;
            row.chat_id = Some(m.chat_id.clone());
            row.chat_title = Some(m.chat_title.chars().take(100).collect());
            // Another runner may have written it: fine either way.
            let _ = links.put_if_version(&row, &v.version).await;
        }
        if let Some(next) = updates.next_offset
            && offset.is_none_or(|o| next > o)
        {
            offsets
                .put(&TelegramOffsetRow {
                    id: TelegramOffsetRow::ID.to_owned(),
                    offset: next,
                })
                .await
                .map_err(storage)?;
        }
        Ok(())
    }
}

fn new_code() -> String {
    // 32 hex chars from a v4 UUID (OS randomness): unguessable, valid in a
    // Telegram `start` parameter.
    uuid::Uuid::new_v4().simple().to_string()
}

#[async_trait]
impl TelegramLinks for BotTelegramLinks {
    fn available(&self) -> bool {
        self.setup.is_some()
    }

    async fn start(&self, ws: &str, now: i64) -> Result<TelegramLink, StoreError> {
        let Some(setup) = &self.setup else {
            return Err(StoreError::Storage("telegram unavailable".into()));
        };
        let code = new_code();
        let row = TelegramLinkRow {
            code: code.clone(),
            workspace_id: ws.to_owned(),
            expires_at: now + LINK_TTL_SECS,
            chat_id: None,
            chat_title: None,
        };
        self.db
            .table::<TelegramLinkRow>()
            .put_if_absent(&row)
            .await
            .map_err(storage)?;
        let base = format!("https://t.me/{}", setup.username);
        Ok(TelegramLink {
            chat_url: format!("{base}?start={code}"),
            group_url: format!("{base}?startgroup={code}"),
            code,
            expires_at: row.expires_at,
        })
    }

    async fn check(&self, ws: &str, code: &str, now: i64) -> Result<LinkState, StoreError> {
        let Some(setup) = &self.setup else {
            return Ok(LinkState::NotFound);
        };
        let links = self.db.table::<TelegramLinkRow>();
        let key = TelegramLinkRow::key_of(code);
        let mine = |r: &Option<TelegramLinkRow>| {
            r.as_ref()
                .filter(|r| r.workspace_id == ws && r.expires_at > now)
                .cloned()
        };
        let Some(row) = mine(&links.get(&key).await.map_err(storage)?) else {
            return Ok(LinkState::NotFound);
        };
        let row = if row.chat_id.is_some() {
            row
        } else {
            self.read_updates(&setup.bot, now).await?;
            match mine(&links.get(&key).await.map_err(storage)?) {
                Some(r) => r,
                None => return Ok(LinkState::NotFound),
            }
        };
        Ok(match row.chat_id {
            Some(chat_id) => LinkState::Linked {
                chat_id,
                chat_title: row.chat_title.unwrap_or_default(),
            },
            None => LinkState::Pending,
        })
    }

    async fn consume(&self, code: &str) {
        if let Err(e) = self
            .db
            .table::<TelegramLinkRow>()
            .delete(&TelegramLinkRow::key_of(code))
            .await
        {
            tracing::warn!(error = %e, "Telegram link code not removed");
        }
    }
}
