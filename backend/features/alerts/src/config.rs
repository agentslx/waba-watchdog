//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles). Tests build `Infra` directly
//! (`Db::memory()`, `FakeTokenVerifier`, `FakeClock`, `RecordingNotifier`).
//!
//! Env:
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig` (the
//!   same table as `workspace`: the owner, language and time zone come from
//!   its rows).
//! - `SES_FROM_ADDRESS`: verified SES identity for Alert emails. Unset: the
//!   emails go to the log (local only, refused when `APP_ENV=prod` or on
//!   Lambda).
//! - `APP_URL`: app origin for deep links in messages (local default
//!   `http://localhost:3000`, required when deployed).
//! - Secret `cipher_master_keys` (env locally, SSM when `SSM_PREFIX` is
//!   set): seals Slack / Discord webhook URLs.
//! - `TELEGRAM_BOT_USERNAME`: the product Telegram bot (without `@`). Set:
//!   secret `telegram_bot_token` is read and Telegram Channels work. Unset:
//!   Telegram Channels are unavailable (the app says so).
//!
//! No `EVENT_BUS_TOPIC_ARN`: `alerts` only consumes events (SNS invokes
//! the Lambda); locally nothing delivers signals to this process.

use std::sync::Arc;

use infra_cipher::Keyring;
use infra_db::DbConfig;
use infra_i18n::Catalog;
use infra_notifier::{
    ActionWebhook, ChannelKind, DiscordWebhook, Dispatcher, Notifier, Secret, SesEmail,
    SlackWebhook, TelegramBot,
};

use crate::data::sender::DevLogNotifier;
use crate::{Infra, TelegramSetup};

pub struct Config {
    pub db: DbConfig,
    /// `None`: emails are logged (local only).
    pub ses_from_address: Option<String>,
    pub app_url: String,
    pub telegram_bot_username: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let ses_from_address = std::env::var("SES_FROM_ADDRESS")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        if ses_from_address.is_none() && infra_env::deployed() {
            return Err("SES_FROM_ADDRESS is required in prod and on Lambda".to_owned());
        }
        let app_url = infra_env::local_default("APP_URL", "http://localhost:3000")?;
        let local = ["http://localhost", "http://127.0.0.1"]
            .iter()
            .any(|p| app_url.starts_with(p));
        if !app_url.starts_with("https://") && !local {
            return Err("APP_URL must be an https:// URL".into());
        }
        let telegram_bot_username = std::env::var("TELEGRAM_BOT_USERNAME")
            .ok()
            .map(|v| v.trim().trim_start_matches('@').to_owned())
            .filter(|v| !v.is_empty());
        let valid_name = |n: &str| {
            (5..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        if telegram_bot_username
            .as_deref()
            .is_some_and(|n| !valid_name(n))
        {
            return Err(
                "TELEGRAM_BOT_USERNAME must be the bot's username (5-32 of [A-Za-z0-9_])".into(),
            );
        }
        Ok(Config {
            db: DbConfig::from_env()?,
            ses_from_address,
            telegram_bot_username,
            app_url: app_url.trim_end_matches('/').to_owned(),
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let email: Arc<dyn Notifier> = match &config.ses_from_address {
            Some(from) => Arc::new(SesEmail::from_env(from.clone()).await),
            None => {
                tracing::warn!("no SES_FROM_ADDRESS: Alert emails are logged (local dev only)");
                Arc::new(DevLogNotifier)
            }
        };
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let telegram = match &config.telegram_bot_username {
            Some(username) => {
                let token = secrets
                    .get(infra_secrets::names::TELEGRAM_BOT_TOKEN)
                    .await?;
                Some(TelegramSetup {
                    bot: Arc::new(TelegramBot::new(http.clone(), Secret::new(token))),
                    username: username.clone(),
                })
            }
            None => None,
        };
        let mut dispatcher = Dispatcher::new()
            .route(ChannelKind::Email, email)
            .route(
                ChannelKind::Slack,
                Arc::new(SlackWebhook::new(http.clone())),
            )
            .route(ChannelKind::Discord, Arc::new(DiscordWebhook::new(http)))
            // Customer-chosen URLs: public addresses only (SSRF guard).
            .route(
                ChannelKind::ActionWebhook,
                Arc::new(ActionWebhook::new(infra_http::public_client(
                    infra_http::DEFAULT_TIMEOUT,
                ))),
            );
        if let Some(t) = &telegram {
            dispatcher = dispatcher.route(ChannelKind::Telegram, t.bot.clone());
        }
        let notifier: Arc<dyn Notifier> = Arc::new(dispatcher);
        let db = config.db.connect().await?;
        Ok(Infra {
            flags: Arc::new(infra_flags::Flags::new(
                db.clone(),
                shared_entities::flag_catalog::CATALOG,
            )),
            db,
            verifier: infra_auth::from_env().await?,
            clock: Arc::new(infra_clock::SystemClock),
            notifier,
            catalog: Arc::new(Catalog::embedded().map_err(|e| e.to_string())?),
            app_url: config.app_url.clone(),
            cipher: Arc::new(Keyring::parse(&keys)?),
            telegram,
            unchecked_webhook_urls: false,
        })
    }
}
