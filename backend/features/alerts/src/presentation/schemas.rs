//! Wire types of the `alerts` API. Error bodies are `{"code": "<stable>"}`.
//! Texts (title, summary, Playbook) are rendered by the backend in the
//! requested `locale`, so the app and every Channel say the same.

use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::Alert;
use crate::domain::entities::delivery::Delivery;
use crate::domain::entities::message::RenderedAlert;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    pub state: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub cursor: Option<String>,
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocaleQuery {
    pub locale: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TemplateJson {
    pub waba_id: String,
    pub id: String,
    pub name: String,
    pub language: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AcknowledgedJson {
    pub at: i64,
    pub by: String,
}

#[derive(Debug, Serialize)]
pub struct ResolvedJson {
    pub at: i64,
    /// Email of the Member; null when the product resolved it.
    pub by: Option<String>,
    /// `by_user` | `superseded`
    pub reason: &'static str,
    pub superseded_by: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AlertJson {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub state: &'static str,
    pub severity: &'static str,
    pub title: String,
    pub summary: String,
    pub template: TemplateJson,
    pub from_category: Option<String>,
    pub to_category: String,
    pub applies_at: Option<i64>,
    pub detected_at: i64,
    pub appeal_until: Option<i64>,
    pub first_seen: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub repeats: u32,
    pub acknowledged: Option<AcknowledgedJson>,
    pub resolved: Option<ResolvedJson>,
}

impl AlertJson {
    pub fn new(a: &Alert, r: &RenderedAlert) -> Self {
        let f = a.reclassification();
        AlertJson {
            id: a.id.clone(),
            kind: a.kind.as_str(),
            state: a.state.as_str(),
            severity: a.severity().as_str(),
            title: r.title.clone(),
            summary: r.summary.clone(),
            template: TemplateJson {
                waba_id: f.template.waba_id.clone(),
                id: f.template.template_id.clone(),
                name: f.template.name.clone(),
                language: f.template.language.clone(),
            },
            from_category: f.from_category.clone(),
            to_category: f.to_category.clone(),
            applies_at: f.applies_at,
            detected_at: f.detected_at,
            appeal_until: a.appeal_until(),
            first_seen: f.first_seen,
            created_at: a.created_at,
            updated_at: a.updated_at,
            repeats: a.repeats,
            acknowledged: a.acknowledged.as_ref().map(|x| AcknowledgedJson {
                at: x.at,
                by: x.by.email.clone(),
            }),
            resolved: a.resolved.as_ref().map(|x| ResolvedJson {
                at: x.at,
                by: x.by.as_ref().map(|b| b.email.clone()),
                reason: x.reason.as_str(),
                superseded_by: x.superseded_by.clone(),
            }),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AlertListJson {
    pub alerts: Vec<AlertJson>,
    pub next: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LinkJson {
    /// `template` | `lint`
    pub kind: &'static str,
    /// App path without the locale prefix.
    pub path: String,
    pub label: String,
}

#[derive(Debug, Serialize)]
pub struct StepJson {
    pub text: String,
    pub link: Option<LinkJson>,
}

#[derive(Debug, Serialize)]
pub struct PlaybookJson {
    pub what: String,
    pub why: String,
    pub steps: Vec<StepJson>,
}

impl PlaybookJson {
    pub fn new(r: &RenderedAlert) -> Self {
        PlaybookJson {
            what: r.what.clone(),
            why: r.why.clone(),
            steps: r
                .steps
                .iter()
                .map(|s| StepJson {
                    text: s.text.clone(),
                    link: s.link.as_ref().map(|(l, label)| LinkJson {
                        kind: l.kind(),
                        path: l.path(),
                        label: label.clone(),
                    }),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DeliveryJson {
    /// `owner-email` or an added Channel's id.
    pub channel_id: String,
    /// Name of an added Channel (null: owner email, or the Channel was
    /// removed).
    pub channel_name: Option<String>,
    /// `email` | `slack` | `discord` | `telegram`
    pub channel: &'static str,
    /// `pending` | `delivered` | `failed` | `skipped`
    pub status: &'static str,
    pub attempts: u32,
    pub last_attempt_at: Option<i64>,
    pub next_attempt_at: Option<i64>,
    pub delivered_at: Option<i64>,
    /// Last failure reason from the Channel (no addresses or tokens).
    pub last_error: Option<String>,
}

impl DeliveryJson {
    pub fn new(d: &Delivery, channel_name: Option<&String>) -> Self {
        DeliveryJson {
            channel_id: d.channel_id.clone(),
            channel_name: channel_name.cloned(),
            channel: d.channel_kind.as_str(),
            status: d.status.as_str(),
            attempts: d.attempts,
            last_attempt_at: d.last_attempt_at,
            next_attempt_at: d.next_attempt_at,
            delivered_at: d.delivered_at,
            last_error: d.last_error.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AlertDetailJson {
    pub alert: AlertJson,
    pub playbook: PlaybookJson,
    pub deliveries: Vec<DeliveryJson>,
}

#[derive(Debug, Serialize)]
pub struct AlertOneJson {
    pub alert: AlertJson,
}
