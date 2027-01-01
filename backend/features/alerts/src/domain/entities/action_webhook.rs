//! Action Webhook (ticket 26): the JSON message an Action Webhook Channel
//! POSTs to the customer's own automation, and its signature.
//!
//! Advisory only: the payload carries a *suggested* action (e.g. `pause`)
//! and its scope (WABA plus Template or Phone Number). WABA Watchdog never
//! performs it; the
//! customer's automation decides. Customer docs: app page
//! `/alerts/channels/action-webhook` (payload schema, verification, n8n and
//! Make recipes).
//!
//! Schema (version [`SCHEMA_VERSION`]; a breaking change bumps it, new
//! fields may be added any time): see [`ActionPayload`]. `facts` and the
//! filled `scope` fields depend on `alert.type` (Reclassification: Template;
//! `quality_downgrade`: Phone Number; `frequency_cap`: WABA;
//! `budget_warning`/`budget_exceeded`: the Budget's WABA, `waba_id: null`
//! for the Workspace scope). v1 was not
//! published before ticket 27, so the quality fields joined v1 without a
//! bump.
//!
//! Signature: `X-Watchdog-Signature: v1=<hex HMAC-SHA256(secret,
//! "<timestamp>.<raw body>")>` with `X-Watchdog-Timestamp: <unix seconds>`
//! (signed again at every attempt). Receivers recompute it over the raw
//! body, compare in constant time and refuse timestamps more than
//! [`REPLAY_WINDOW_SECS`] away from their clock ([`verify`] is the
//! reference). `X-Watchdog-Delivery` (the payload `id`) is stable across
//! retries: delivery is at-least-once, so receivers dedupe on it.

use chrono::{DateTime, SecondsFormat};
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::Sha256;

use crate::domain::entities::alert::{Alert, AlertFacts, AlertKind, AlertState};
use shared_entities::cost_impact::CostImpact;
use shared_entities::phone_quality::QualityRating;

use crate::domain::entities::message::{AppLink, MessageEvent, OutgoingMessage};

pub const SCHEMA_VERSION: u32 = 1;
pub const SIGNATURE_HEADER: &str = "X-Watchdog-Signature";
pub const TIMESTAMP_HEADER: &str = "X-Watchdog-Timestamp";
pub const EVENT_HEADER: &str = "X-Watchdog-Event";
pub const ID_HEADER: &str = "X-Watchdog-Delivery";
/// Receivers refuse a timestamp further than this from their clock.
pub const REPLAY_WINDOW_SECS: i64 = 300;
/// Signing secrets look like `whsec_<64 hex>`; the whole string is the key.
pub const SECRET_PREFIX: &str = "whsec_";

/// The text every payload carries.
pub const ADVISORY_NOTICE: &str = "Advisory only: WABA Watchdog never acts on your systems. \
     suggested_action is a suggestion; your automation decides what to do.";

/// What we suggest the customer's automation could do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Pause sending (campaigns, flows) that use the Template.
    Pause,
    /// Look at the Template before Meta applies the change, or at what is
    /// sent from a Phone Number whose Quality Rating dropped.
    Review,
    /// Nothing to do automatically; for information.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuggestedAction {
    pub action: ActionKind,
    /// What the action applies to: `template` | `phone_number` | `waba`
    /// (see the payload `scope`).
    pub target: &'static str,
    /// Stable reason code, e.g. `reclassified_to_marketing`.
    pub reason: &'static str,
}

/// The suggestion for one Alert. A resolved Alert suggests nothing.
pub fn suggest(alert: &Alert) -> SuggestedAction {
    let (action, target, reason) = match &alert.facts {
        AlertFacts::Quality(q) => {
            let (action, reason) = match q.to_rating {
                QualityRating::Red => (ActionKind::Review, "quality_dropped_to_red"),
                QualityRating::Yellow => (ActionKind::Review, "quality_dropped_to_yellow"),
                QualityRating::Green => (ActionKind::None, "quality_changed"),
            };
            (action, "phone_number", reason)
        }
        AlertFacts::Budget(b) => {
            let reason = match b.threshold {
                shared_entities::budget::BudgetThresholdLevel::Exceeded => "budget_exceeded",
                shared_entities::budget::BudgetThresholdLevel::Warning => "budget_warning",
            };
            (ActionKind::Review, "budget", reason)
        }
        AlertFacts::FrequencyCap(_) => (ActionKind::Pause, "waba", "frequency_cap_spike"),
        AlertFacts::Reclassification(r) => {
            let marketing = r.to_is("MARKETING");
            let (action, reason) = match (alert.kind, marketing) {
                (AlertKind::ReclassificationApplied, true) => {
                    (ActionKind::Pause, "reclassified_to_marketing")
                }
                (AlertKind::ReclassificationImpending, true) => (
                    ActionKind::Review,
                    "reclassification_to_marketing_announced",
                ),
                (AlertKind::ReclassificationApplied, false) => (ActionKind::None, "reclassified"),
                (AlertKind::ReclassificationImpending, false) => {
                    (ActionKind::None, "reclassification_announced")
                }
                // Not a Reclassification kind; cannot carry these facts.
                (AlertKind::QualityDowngrade, _)
                | (AlertKind::BudgetWarning, _)
                | (AlertKind::BudgetExceeded, _)
                | (AlertKind::FrequencyCap, _) => (ActionKind::None, "reclassified"),
            };
            (action, "template", reason)
        }
    };
    let action = if alert.state == AlertState::Resolved {
        ActionKind::None
    } else {
        action
    };
    SuggestedAction {
        action,
        target,
        reason,
    }
}

/// Where the suggestion applies. Ids are Meta's strings. Template fields
/// are set for Reclassification Alerts, Phone Number fields for quality
/// Alerts; `waba_id` is set for every Alert except a Workspace-scope
/// Budget Alert. Non-applicable fields are `null` (never `""`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Scope {
    pub waba_id: Option<String>,
    pub template_id: Option<String>,
    pub template_name: Option<String>,
    pub template_language: Option<String>,
    pub phone_number_id: Option<String>,
    pub display_phone_number: Option<String>,
}

fn scope(alert: &Alert) -> Scope {
    match &alert.facts {
        AlertFacts::Reclassification(r) => Scope {
            waba_id: Some(r.template.waba_id.clone()),
            template_id: Some(r.template.template_id.clone()),
            template_name: Some(r.template.name.clone()),
            template_language: r.template.language.clone(),
            phone_number_id: None,
            display_phone_number: None,
        },
        AlertFacts::Quality(q) => Scope {
            waba_id: Some(q.phone.waba_id.clone()),
            template_id: None,
            template_name: None,
            template_language: None,
            phone_number_id: Some(q.phone.phone_number_id.clone()),
            display_phone_number: q.phone.display_phone_number.clone(),
        },
        AlertFacts::Budget(b) => Scope {
            waba_id: b.waba_id.clone(),
            template_id: None,
            template_name: None,
            template_language: None,
            phone_number_id: None,
            display_phone_number: None,
        },
        AlertFacts::FrequencyCap(f) => Scope {
            waba_id: Some(f.waba_id.clone()),
            template_id: None,
            template_name: None,
            template_language: None,
            phone_number_id: None,
            display_phone_number: None,
        },
    }
}

/// Unix seconds as RFC 3339 UTC (`2027-01-15T10:00:00Z`).
fn rfc3339(unix: i64) -> String {
    DateTime::from_timestamp(unix, 0)
        .unwrap_or_default()
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Schema v1. `alert`, `scope`, `facts` and `playbook` are `null` in the
/// `test` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionPayload {
    pub schema_version: u32,
    /// `alert.opened` | `test`
    pub event: &'static str,
    /// Stable per Alert (the Alert id), same on every retry; `test-<unix>`.
    pub id: String,
    pub sent_at: String,
    /// Always `true`.
    pub advisory: bool,
    pub notice: &'static str,
    /// Language of the texts.
    pub locale: String,
    pub workspace_id: Option<String>,
    pub suggested_action: SuggestedAction,
    pub scope: Option<Scope>,
    pub alert: Option<AlertJson>,
    pub facts: Option<FactsJson>,
    pub playbook: Option<PlaybookJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertJson {
    pub id: String,
    /// Alert type, e.g. `reclassification_applied`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// `info` | `warning` | `critical`
    pub severity: &'static str,
    /// `open` | `acknowledged` | `resolved`
    pub state: &'static str,
    pub created_at: String,
    pub title: String,
    pub summary: String,
    /// The Alert in the app.
    pub url: String,
}

/// Facts per Alert type (read `alert.type`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum FactsJson {
    Reclassification(ReclassificationFactsJson),
    Quality(QualityFactsJson),
    Budget(BudgetFactsJson),
    FrequencyCap(FrequencyCapFactsJson),
}

/// Budget facts (ticket 32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetFactsJson {
    /// `workspace` | `waba`
    pub scope: &'static str,
    pub waba_id: Option<String>,
    pub local_date: String,
    pub threshold_percent: i64,
    pub budget_currency: String,
    pub budget_micros: i64,
    pub spent_micros: i64,
    pub conversion_missing: bool,
    pub detected_at: String,
}

/// Reclassification facts (Meta's Category spelling).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReclassificationFactsJson {
    pub from_category: Option<String>,
    pub to_category: String,
    pub applies_at: Option<String>,
    pub detected_at: String,
    /// Applied: last day to appeal with Meta.
    pub appeal_until: Option<String>,
    /// Cost impact when known; absent when unknown (never guessed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_impact: Option<CostImpact>,
}

/// Quality Rating facts (Meta's spelling: `GREEN` | `YELLOW` | `RED`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QualityFactsJson {
    /// Rating before the drop; `null` on the first reading of the number.
    pub from_quality: Option<&'static str>,
    pub to_quality: &'static str,
    pub detected_at: String,
    /// Found on the first reading (connect / first poll); may be older.
    pub first_seen: bool,
}

/// Frequency-Cap spike facts (ticket 33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FrequencyCapFactsJson {
    pub count: i64,
    pub window_start: String,
    pub window_minutes: u32,
    pub detected_at: String,
}

fn facts(alert: &Alert) -> FactsJson {
    match &alert.facts {
        AlertFacts::Reclassification(r) => FactsJson::Reclassification(ReclassificationFactsJson {
            from_category: r.from_category.clone(),
            to_category: r.to_category.clone(),
            applies_at: r.applies_at.map(rfc3339),
            detected_at: rfc3339(r.detected_at),
            appeal_until: alert.appeal_until().map(rfc3339),
            cost_impact: r.cost_impact.clone(),
        }),
        AlertFacts::Quality(q) => FactsJson::Quality(QualityFactsJson {
            from_quality: q.from_rating.map(QualityRating::as_str),
            to_quality: q.to_rating.as_str(),
            detected_at: rfc3339(q.detected_at),
            first_seen: q.first_seen,
        }),
        AlertFacts::Budget(b) => FactsJson::Budget(BudgetFactsJson {
            scope: b.scope.as_str(),
            waba_id: b.waba_id.clone(),
            local_date: b.local_date.clone(),
            threshold_percent: b.threshold_percent,
            budget_currency: b.budget_currency.clone(),
            budget_micros: b.budget_micros,
            spent_micros: b.spent_micros,
            conversion_missing: b.conversion_missing,
            detected_at: rfc3339(b.detected_at),
        }),
        AlertFacts::FrequencyCap(f) => FactsJson::FrequencyCap(FrequencyCapFactsJson {
            count: f.count,
            window_start: rfc3339(f.window_start),
            window_minutes: f.window_minutes,
            detected_at: rfc3339(f.detected_at),
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlaybookJson {
    pub what: String,
    pub why: String,
    pub steps: Vec<StepJson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepJson {
    pub text: String,
    pub url: Option<String>,
}

/// The payload of one message. `link` turns app links into absolute URLs.
pub fn payload(m: &OutgoingMessage, link: &dyn Fn(&AppLink) -> String, now: i64) -> ActionPayload {
    let base = |event, id, workspace_id| ActionPayload {
        schema_version: SCHEMA_VERSION,
        event,
        id,
        sent_at: rfc3339(now),
        advisory: true,
        notice: ADVISORY_NOTICE,
        locale: m.locale.clone(),
        workspace_id,
        suggested_action: SuggestedAction {
            action: ActionKind::None,
            target: "template",
            reason: "test",
        },
        scope: None,
        alert: None,
        facts: None,
        playbook: None,
    };
    let MessageEvent::Alert { alert, rendered } = &m.event else {
        return base("test", format!("test-{now}"), None);
    };
    ActionPayload {
        suggested_action: suggest(alert),
        scope: Some(scope(alert)),
        alert: Some(AlertJson {
            id: alert.id.clone(),
            kind: alert.kind.as_str(),
            severity: alert.severity().as_str(),
            state: alert.state.as_str(),
            created_at: rfc3339(alert.created_at),
            title: rendered.title.clone(),
            summary: rendered.summary.clone(),
            url: link(&AppLink::Alert {
                alert_id: alert.id.clone(),
            }),
        }),
        facts: Some(facts(alert)),
        playbook: Some(PlaybookJson {
            what: rendered.what.clone(),
            why: rendered.why.clone(),
            steps: rendered
                .steps
                .iter()
                .map(|s| StepJson {
                    text: s.text.clone(),
                    url: s
                        .link
                        .as_ref()
                        .map(|(l, _)| link(&AppLink::Page(l.clone()))),
                })
                .collect(),
        }),
        ..base(
            "alert.opened",
            alert.id.clone(),
            Some(alert.workspace_id.clone()),
        )
    }
}

fn mac(secret: &str, timestamp: &str, body: &str) -> Hmac<Sha256> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body.as_bytes());
    mac
}

/// `v1=<hex HMAC-SHA256(secret, "<timestamp>.<body>")>`.
pub fn sign(secret: &str, timestamp: i64, body: &str) -> String {
    let tag = mac(secret, &timestamp.to_string(), body)
        .finalize()
        .into_bytes();
    format!("v1={}", hex::encode(tag))
}

/// The headers of one attempt (besides `Content-Type: application/json`).
pub fn headers(
    secret: &str,
    id: &str,
    event: &str,
    timestamp: i64,
    body: &str,
) -> Vec<(String, String)> {
    vec![
        (TIMESTAMP_HEADER.to_owned(), timestamp.to_string()),
        (SIGNATURE_HEADER.to_owned(), sign(secret, timestamp, body)),
        (EVENT_HEADER.to_owned(), event.to_owned()),
        (ID_HEADER.to_owned(), id.to_owned()),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// Missing or badly formed timestamp or signature.
    Malformed,
    /// The timestamp is outside the replay window.
    Expired,
    /// Wrong secret, changed body or timestamp.
    Mismatch,
}

/// What a receiver does (reference for the docs and tests): parse, check
/// the replay window, recompute and compare in constant time.
pub fn verify(
    secret: &str,
    timestamp: &str,
    signature: &str,
    body: &str,
    now: i64,
) -> Result<(), VerifyError> {
    let ts: i64 = timestamp
        .trim()
        .parse()
        .map_err(|_| VerifyError::Malformed)?;
    let tag = signature
        .trim()
        .strip_prefix("v1=")
        .and_then(|h| hex::decode(h).ok())
        .ok_or(VerifyError::Malformed)?;
    if (now - ts).abs() > REPLAY_WINDOW_SECS {
        return Err(VerifyError::Expired);
    }
    mac(secret, timestamp.trim(), body)
        .verify_slice(&tag)
        .map_err(|_| VerifyError::Mismatch)
}
