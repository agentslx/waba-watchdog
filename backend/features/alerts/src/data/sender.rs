//! Channel sends through `infra-notifier`, plus the small infra adapters
//! (flags, health counter, dev log mailer).

use std::sync::Arc;

use async_trait::async_trait;
use infra_flags::Flags;
use infra_health::HealthCounters;
use infra_notifier::{
    DeliveryError, Destination, Link, Notification, Notifier, Secret, Severity as NSeverity,
};

use infra_clock::SharedClock;

use crate::domain::entities::action_webhook;
use crate::domain::entities::alert::Severity;
use crate::domain::entities::channel::Address;
use crate::domain::entities::delivery::SendOutcome;
use crate::domain::entities::message::{AppLink, OutgoingMessage};
use crate::domain::repositories::{AlertSender, DeliveryHealth, FeatureFlags};

/// App path of one Alert (`/alerts/view/?id=`).
pub fn alert_path(alert_id: &str) -> String {
    format!("/alerts/view/?id={alert_id}")
}

/// Absolute app URL: `<app url>/<locale><path>` (the app has a locale
/// prefix on every page).
pub fn app_url(base: &str, locale: &str, path: &str) -> String {
    format!("{}/{locale}{path}", base.trim_end_matches('/'))
}

pub struct NotifierSender {
    notifier: Arc<dyn Notifier>,
    app_url: String,
    /// Signing time of Action Webhook attempts.
    clock: SharedClock,
}

impl NotifierSender {
    pub fn new(
        notifier: Arc<dyn Notifier>,
        app_url: impl Into<String>,
        clock: SharedClock,
    ) -> Self {
        Self {
            notifier,
            app_url: app_url.into(),
            clock,
        }
    }

    fn link(&self, locale: &str, target: &AppLink) -> String {
        app_url(
            &self.app_url,
            locale,
            &match target {
                AppLink::Alert { alert_id } => alert_path(alert_id),
                AppLink::Page(page) => page.path(),
                AppLink::Channels => CHANNELS_PATH.to_owned(),
            },
        )
    }

    /// The Action Webhook request: the versioned JSON payload, signed now.
    fn action_webhook(&self, url: &str, secret: &str, m: &OutgoingMessage) -> Destination {
        let now = self.clock.now();
        let link = |l: &AppLink| self.link(&m.locale, l);
        let p = action_webhook::payload(m, &link, now);
        let body = serde_json::to_string(&p).unwrap_or_default();
        Destination::ActionWebhook {
            url: Secret::new(url),
            headers: action_webhook::headers(secret, &p.id, p.event, now, &body),
            body,
        }
    }
}

/// App path of the Channels settings page.
pub const CHANNELS_PATH: &str = "/alerts/channels/";

/// Where a text message goes (an Action Webhook gets its signed body from
/// `NotifierSender::action_webhook` instead).
fn destination(a: &Address) -> Destination {
    match a {
        Address::Email { to } => Destination::Email { to: to.clone() },
        Address::Slack { webhook_url } => Destination::Slack {
            webhook_url: Secret::new(webhook_url.clone()),
        },
        Address::Discord { webhook_url } => Destination::Discord {
            webhook_url: Secret::new(webhook_url.clone()),
        },
        Address::Telegram { chat_id } => Destination::Telegram {
            chat_id: chat_id.clone(),
        },
        Address::ActionWebhook { url, .. } => Destination::ActionWebhook {
            url: Secret::new(url.clone()),
            body: String::new(),
            headers: vec![],
        },
    }
}

#[async_trait]
impl AlertSender for NotifierSender {
    async fn send(&self, to: &Address, m: &OutgoingMessage) -> SendOutcome {
        let links = m
            .links
            .iter()
            .map(|l| Link {
                label: l.label.clone(),
                url: self.link(&m.locale, &l.target),
            })
            .collect();
        let n = Notification {
            title: m.title.clone(),
            body: m.body.clone(),
            severity: match m.severity {
                Severity::Info => NSeverity::Info,
                Severity::Warning => NSeverity::Warning,
                Severity::Critical => NSeverity::Critical,
            },
            links,
        };
        let to = match to {
            Address::ActionWebhook {
                url,
                signing_secret,
            } => self.action_webhook(url, signing_secret, m),
            other => destination(other),
        };
        match self.notifier.send(&to, &n).await {
            Ok(()) => SendOutcome::Delivered,
            Err(DeliveryError::Retryable {
                reason,
                retry_after,
            }) => SendOutcome::Retryable {
                reason,
                retry_after: retry_after.map(|d| d.as_secs() as i64),
            },
            Err(DeliveryError::Permanent { reason }) => SendOutcome::Permanent { reason },
        }
    }
}

/// Local dev without SES: logs the email instead of sending it. Refused in
/// prod and on Lambda (`config.rs`). Webhook URLs stay hidden
/// (`Destination` Debug).
pub struct DevLogNotifier;

#[async_trait]
impl Notifier for DevLogNotifier {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        let links: Vec<&str> = n.links.iter().map(|l| l.url.as_str()).collect();
        tracing::warn!(?to, subject = %n.title, body = %n.body, ?links, "DEV ONLY Alert email (no SES_FROM_ADDRESS)");
        Ok(())
    }
}

pub struct SharedFeatureFlags {
    flags: Arc<Flags>,
}

impl SharedFeatureFlags {
    pub fn new(flags: Arc<Flags>) -> Self {
        Self { flags }
    }
}

#[async_trait]
impl FeatureFlags for SharedFeatureFlags {
    async fn enabled(&self, name: &str, workspace_id: &str) -> bool {
        self.flags.enabled(name, Some(workspace_id)).await
    }
}

pub struct HealthDeliveryCounter(pub HealthCounters);

#[async_trait]
impl DeliveryHealth for HealthDeliveryCounter {
    async fn failed(&self) {
        self.0
            .incr(infra_health::counters::DELIVERY_FAILED, 1)
            .await;
    }
}
