//! Rendered (localized) Alert texts and the message a Channel gets. Plain
//! text only: each Channel impl escapes and formats it.

use crate::domain::entities::alert::{Alert, Severity};
use crate::domain::entities::playbook::DeepLink;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedStep {
    pub text: String,
    /// Deep link and its label.
    pub link: Option<(DeepLink, String)>,
}

/// One Alert with its Playbook in one locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedAlert {
    pub locale: String,
    pub title: String,
    pub summary: String,
    pub what: String,
    pub why: String,
    pub steps: Vec<RenderedStep>,
    /// Labels for the message layout.
    pub labels: MessageLabels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLabels {
    pub what: String,
    pub why: String,
    pub next_steps: String,
    pub open_alert: String,
    pub footer: String,
}

/// A link in a message: an app page (absolute URL built by the sender).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppLink {
    Alert {
        alert_id: String,
    },
    Page(DeepLink),
    /// The Channels settings page.
    Channels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLink {
    pub label: String,
    pub target: AppLink,
}

/// What a message is about. Text Channels only use the rendered texts;
/// the Action Webhook builds its structured payload from it
/// (`action_webhook::payload`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageEvent {
    /// An Alert and its rendered Playbook, as sent.
    Alert {
        alert: Box<Alert>,
        rendered: Box<RenderedAlert>,
    },
    /// The 'send test' message.
    Test,
}

/// What a Channel sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    pub locale: String,
    pub title: String,
    pub body: String,
    pub severity: Severity,
    pub links: Vec<MessageLink>,
    pub event: MessageEvent,
}

impl OutgoingMessage {
    /// The message for one Alert: summary, what happened, why it matters,
    /// numbered next steps; links: the Alert first, then the Playbook's.
    pub fn compose(alert: &Alert, r: &RenderedAlert) -> OutgoingMessage {
        let mut body = format!(
            "{}\n\n{}\n{}\n\n{}\n{}\n\n{}\n",
            r.summary, r.labels.what, r.what, r.labels.why, r.why, r.labels.next_steps
        );
        for (i, s) in r.steps.iter().enumerate() {
            body.push_str(&format!("{}. {}\n", i + 1, s.text));
        }
        body.push('\n');
        body.push_str(&r.labels.footer);
        let mut links = vec![MessageLink {
            label: r.labels.open_alert.clone(),
            target: AppLink::Alert {
                alert_id: alert.id.clone(),
            },
        }];
        for s in &r.steps {
            if let Some((link, label)) = &s.link {
                let target = AppLink::Page(link.clone());
                if !links.iter().any(|l| l.target == target) {
                    links.push(MessageLink {
                        label: label.clone(),
                        target,
                    });
                }
            }
        }
        OutgoingMessage {
            locale: r.locale.clone(),
            title: r.title.clone(),
            body,
            severity: alert.severity(),
            links,
            event: MessageEvent::Alert {
                alert: Box::new(alert.clone()),
                rendered: Box::new(r.clone()),
            },
        }
    }
}
