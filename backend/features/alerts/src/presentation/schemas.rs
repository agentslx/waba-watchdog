//! Wire types of the `alerts` API. Error bodies are `{"code": "<stable>"}`.
//! Texts (title, summary, Playbook) are rendered by the backend in the
//! requested `locale`, so the app and every Channel say the same.

use serde::{Deserialize, Serialize};
use shared_entities::cost_impact::CostImpact;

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

/// The Phone Number of a quality Alert.
#[derive(Debug, Serialize)]
pub struct PhoneNumberJson {
    pub waba_id: String,
    pub id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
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
    /// `by_user` | `superseded` | `recovered`
    pub reason: &'static str,
    pub superseded_by: Option<String>,
    /// Recovered only: the Quality Rating it came back to.
    pub recovered_to: Option<&'static str>,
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
    /// Reclassification Alerts; null for quality Alerts.
    pub template: Option<TemplateJson>,
    pub from_category: Option<String>,
    pub to_category: Option<String>,
    /// Quality Alerts; null otherwise.
    pub phone_number: Option<PhoneNumberJson>,
    /// Where the drop started (`GREEN|YELLOW|RED`); null = not known.
    pub from_quality: Option<&'static str>,
    pub to_quality: Option<&'static str>,
    /// Budget Alerts only; null otherwise.
    pub budget: Option<BudgetJson>,
    pub applies_at: Option<i64>,
    pub detected_at: i64,
    pub appeal_until: Option<i64>,
    /// Cost impact of a Reclassification; null when unknown.
    pub cost_impact: Option<CostImpact>,
    /// Why the cost impact is unknown (`volume`/`gap`); null when known.
    pub cost_impact_unknown: Option<&'static str>,
    pub first_seen: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub repeats: u32,
    pub acknowledged: Option<AcknowledgedJson>,
    pub resolved: Option<ResolvedJson>,
}

/// Facts of a Budget Alert (ticket 32).
#[derive(Debug, Serialize)]
pub struct BudgetJson {
    /// `workspace` | `waba`
    pub scope: &'static str,
    pub waba_id: Option<String>,
    pub local_date: String,
    pub threshold_percent: i64,
    pub budget_micros: i64,
    pub spent_micros: i64,
    pub currency: String,
    /// True when a spend row had no FX rate and was evaluated unconverted.
    pub conversion_missing: bool,
}

impl AlertJson {
    pub fn new(a: &Alert, r: &RenderedAlert) -> Self {
        let f = a.reclassification();
        let q = a.quality();
        let b = a.budget();
        let freq = a.frequency_cap();
        AlertJson {
            id: a.id.clone(),
            kind: a.kind.as_str(),
            state: a.state.as_str(),
            severity: a.severity().as_str(),
            title: r.title.clone(),
            summary: r.summary.clone(),
            template: f.map(|f| TemplateJson {
                waba_id: f.template.waba_id.clone(),
                id: f.template.template_id.clone(),
                name: f.template.name.clone(),
                language: f.template.language.clone(),
            }),
            from_category: f.and_then(|f| f.from_category.clone()),
            to_category: f.map(|f| f.to_category.clone()),
            phone_number: q.map(|q| PhoneNumberJson {
                waba_id: q.phone.waba_id.clone(),
                id: q.phone.phone_number_id.clone(),
                display_phone_number: q.phone.display_phone_number.clone(),
                verified_name: q.phone.verified_name.clone(),
            }),
            from_quality: q.and_then(|q| q.from_rating).map(|r| r.as_str()),
            to_quality: q.map(|q| q.to_rating.as_str()),
            budget: b.map(|b| BudgetJson {
                scope: b.scope.as_str(),
                waba_id: b.waba_id.clone(),
                local_date: b.local_date.clone(),
                threshold_percent: b.threshold_percent,
                budget_micros: b.budget_micros,
                spent_micros: b.spent_micros,
                currency: b.budget_currency.clone(),
                conversion_missing: b.conversion_missing,
            }),
            applies_at: f.and_then(|f| f.applies_at),
            detected_at: f
                .map(|f| f.detected_at)
                .or(q.map(|q| q.detected_at))
                .or(b.map(|b| b.detected_at))
                .or(freq.map(|f| f.detected_at))
                .unwrap_or(a.created_at),
            appeal_until: a.appeal_until(),
            cost_impact: f.and_then(|f| f.cost_impact.clone()),
            cost_impact_unknown: f.and_then(|f| f.cost_impact_unknown).map(|u| u.as_str()),
            first_seen: a.first_seen(),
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
                recovered_to: x.recovered_to.map(|r| r.as_str()),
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
