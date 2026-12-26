//! Dev command: sends a localized test notification to one Channel.
//!
//! `make notify-test CHANNEL=slack LOCALE=vi` or
//! `cargo run -p notify-test -- <slack|discord|telegram|email> [locale]`.
//!
//! Env (never commit real values):
//! - slack:    `SLACK_WEBHOOK_URL`
//! - discord:  `DISCORD_WEBHOOK_URL`
//! - telegram: `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID`
//! - email:    `SES_FROM_ADDRESS`, `NOTIFY_EMAIL_TO`, plus AWS credentials/region
//! - optional: `NOTIFY_WORKSPACE` (default `Demo`), `APP_URL` (default `http://localhost:3000`)

use std::process::ExitCode;
use std::sync::Arc;

use infra_i18n::{Args, Catalog, Locale};
use infra_notifier::{
    DEFAULT_TIMEOUT, Destination, DiscordWebhook, Link, Notification, Notifier, Secret, SesEmail,
    Severity, SlackWebhook, TelegramBot, http_client,
};

const USAGE: &str = "usage: notify-test <slack|discord|telegram|email> [locale]";

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<String, String> {
    let mut args = std::env::args().skip(1);
    let channel = args.next().ok_or(USAGE)?;
    let locale = Locale::from_tag(&args.next().unwrap_or_else(|| "en".into()));

    let (notifier, to) = channel_from_env(&channel).await?;
    let notification = test_notification(locale)?;
    notifier
        .send(&to, &notification)
        .await
        .map_err(|e| format!("not delivered ({channel}, {}): {e}", locale.tag()))?;
    Ok(format!("delivered ({channel}, {})", locale.tag()))
}

fn test_notification(locale: Locale) -> Result<Notification, String> {
    let catalog = Catalog::embedded().map_err(|e| e.to_string())?;
    let workspace = env_or("NOTIFY_WORKSPACE", "Demo");
    let app_url = env_or("APP_URL", "http://localhost:3000");
    let none = Args::new();
    Ok(Notification {
        title: catalog.render(locale, "test-notification-title", &none),
        body: catalog.render(
            locale,
            "test-notification-body",
            &Args::new().str("workspace", workspace),
        ),
        severity: Severity::Info,
        links: vec![Link {
            label: catalog.render(locale, "notification-open-dashboard", &none),
            url: app_url,
        }],
    })
}

async fn channel_from_env(channel: &str) -> Result<(Arc<dyn Notifier>, Destination), String> {
    let client = http_client(DEFAULT_TIMEOUT);
    Ok(match channel {
        "slack" => (
            Arc::new(SlackWebhook::new(client)),
            Destination::Slack {
                webhook_url: Secret::new(env("SLACK_WEBHOOK_URL")?),
            },
        ),
        "discord" => (
            Arc::new(DiscordWebhook::new(client)),
            Destination::Discord {
                webhook_url: Secret::new(env("DISCORD_WEBHOOK_URL")?),
            },
        ),
        "telegram" => (
            Arc::new(TelegramBot::new(
                client,
                Secret::new(env("TELEGRAM_BOT_TOKEN")?),
            )),
            Destination::Telegram {
                chat_id: env("TELEGRAM_CHAT_ID")?,
            },
        ),
        "email" => (
            Arc::new(SesEmail::from_env(env("SES_FROM_ADDRESS")?).await),
            Destination::Email {
                to: env("NOTIFY_EMAIL_TO")?,
            },
        ),
        other => return Err(format!("unknown channel {other:?}\n{USAGE}")),
    })
}

fn env(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("{name} is not set"))
}

fn env_or(name: &str, default: &str) -> String {
    env(name).unwrap_or_else(|_| default.to_owned())
}
