//! Signal in -> Alert. Rules:
//!
//! - A signal (event id) is handled once: a redelivery is a `Duplicate`.
//! - At most one active Alert per [`Alert::dedupe_key`] (type + Template).
//!   A signal about the same fact (same target Category) joins it
//!   (`repeats` + 1, no new delivery); a different fact replaces it (the
//!   old one is resolved as superseded).
//! - An Applied Reclassification also supersedes the Impending Alert of
//!   the same Template.
//! - A new Alert is sent to Channels only if the Workspace's effective
//!   Alert Thresholds allow it (`threshold::delivers`); it keeps the
//!   current version of its Playbook texts. Both are read once, at
//!   creation.
//! - The new Alert, its active key, the signal marker, one outbox Delivery
//!   per routed Channel and the superseded Alerts are written in one
//!   transaction (outbox pattern). Sending happens after (`deliver`).

use sha2::{Digest, Sha256};
use shared_entities::budget::BudgetThresholdReached;
use shared_entities::frequency_cap::FrequencyCapCounted;
use shared_entities::phone_quality::PhoneQualityChanged;
use shared_entities::reclassification::ReclassificationDetected;

use crate::domain::entities::alert::{
    Alert, AlertState, QualityDecision, Resolution, Resolved, alert_id, quality_decision,
    quality_key,
};
use crate::domain::entities::channel::route;
use crate::domain::entities::delivery::Delivery;
use crate::domain::entities::threshold::{
    FREQUENCY_CAP_COOLDOWN_MINUTES, FREQUENCY_CAP_FAILURES, delivers,
};
use crate::domain::repositories::{
    AlertRepository, ChannelDirectory, JoinAlert, OpenAlert, PlaybookRepository, StoreError,
    Stored, ThresholdRepository,
};
use crate::domain::usecases::playbook::version_for_new;
use crate::domain::usecases::thresholds::effective_thresholds;

pub struct RaiseDeps<'a> {
    pub alerts: &'a dyn AlertRepository,
    pub channels: &'a dyn ChannelDirectory,
    pub thresholds: &'a dyn ThresholdRepository,
    pub playbooks: &'a dyn PlaybookRepository,
}

// Short-lived result value; boxing the Alert would only add noise.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Raised {
    Opened {
        alert: Alert,
        deliveries: Vec<Delivery>,
        /// Ids of the Alerts it superseded.
        superseded: Vec<String>,
    },
    /// Same fact as an active Alert: joined it.
    Joined { alert_id: String },
    /// This signal was handled before.
    Duplicate,
    /// The signal ended the active Alert (quality recovered).
    Resolved { alert_id: String },
    /// Nothing to do (a recovery with no Alert, or only part of the way).
    Ignored,
}

fn digest(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Opens (or joins, or drops) the Alert for one Reclassification signal.
pub async fn raise_reclassification(
    deps: &RaiseDeps<'_>,
    signal_id: &str,
    s: &ReclassificationDetected,
    now: i64,
) -> Result<Raised, StoreError> {
    let ws = s.workspace_id.as_str();
    if deps.alerts.signal_seen(ws, signal_id).await? {
        return Ok(Raised::Duplicate);
    }
    let alert = Alert::from_reclassification(alert_id(now, &digest(signal_id)), signal_id, s, now);
    raise(deps, alert, now).await
}

/// Budget threshold signal (`budget.threshold_reached`, ticket 32) -> a
/// Budget Alert for the Workspace or WABA local day. The stable event id
/// (`day + scope + level`) drops redeliveries; `spend` also keeps a
/// fired-marker per day and threshold.
pub async fn raise_budget(
    deps: &RaiseDeps<'_>,
    signal_id: &str,
    s: &BudgetThresholdReached,
    now: i64,
) -> Result<Raised, StoreError> {
    let ws = s.workspace_id.as_str();
    if deps.alerts.signal_seen(ws, signal_id).await? {
        return Ok(Raised::Duplicate);
    }
    let alert = Alert::from_budget(alert_id(now, &digest(signal_id)), signal_id, s, now);
    raise(deps, alert, now).await
}

/// Frequency-Cap Failure count (`frequency_cap.counted`, ticket 33) -> a
/// spike Alert for the WABA when the window count reaches the Workspace's
/// effective threshold. A per-WABA cooldown suppresses further spikes for
/// the configured time (`frequency_cap_cooldown_minutes`, default 60).
pub async fn raise_frequency_cap(
    deps: &RaiseDeps<'_>,
    signal_id: &str,
    s: &FrequencyCapCounted,
    now: i64,
) -> Result<Raised, StoreError> {
    let ws = s.workspace_id.as_str();
    if deps.alerts.signal_seen(ws, signal_id).await? {
        return Ok(Raised::Duplicate);
    }
    let thresholds = effective_thresholds(deps.thresholds, ws).await?;
    if s.count < thresholds.int(FREQUENCY_CAP_FAILURES) {
        return Ok(Raised::Ignored);
    }
    let cooldown_secs = thresholds
        .int(FREQUENCY_CAP_COOLDOWN_MINUTES)
        .max(1)
        .saturating_mul(60);
    if !deps
        .alerts
        .claim_frequency_cap_cooldown(ws, &s.waba_id, now, cooldown_secs)
        .await?
    {
        return Ok(Raised::Ignored);
    }
    let alert = Alert::from_frequency_cap(alert_id(now, &digest(signal_id)), signal_id, s, now);
    match raise(deps, alert, now).await {
        Ok(raised) => Ok(raised),
        Err(e) => {
            let _ = deps
                .alerts
                .release_frequency_cap_cooldown(ws, &s.waba_id)
                .await;
            Err(e)
        }
    }
}

/// Quality Rating signal (`phone_quality.changed`) -> the Phone Number's
/// quality Alert, by [`quality_decision`]: a downgrade opens (or joins, or
/// escalates) it; a recovery back to where the drop started resolves it
/// (`recovered`, no delivery). Retries once when a concurrent write won.
pub async fn raise_quality(
    deps: &RaiseDeps<'_>,
    signal_id: &str,
    s: &PhoneQualityChanged,
    now: i64,
) -> Result<Raised, StoreError> {
    let ws = s.workspace_id.as_str();
    if deps.alerts.signal_seen(ws, signal_id).await? {
        return Ok(Raised::Duplicate);
    }
    let key = quality_key(&s.phone_number_id);
    let mut tries = 0;
    loop {
        tries += 1;
        let active = deps.alerts.active(ws, &key).await?;
        let facts = active.as_ref().and_then(|a| a.item.quality());
        match quality_decision(facts, s) {
            QualityDecision::Ignore => return Ok(Raised::Ignored),
            QualityDecision::Open { from_rating } => {
                let id = alert_id(now, &digest(signal_id));
                let alert = Alert::from_quality(id, signal_id, s, from_rating, now);
                return raise(deps, alert, now).await;
            }
            QualityDecision::Join => {
                let alert = Alert::from_quality(String::new(), signal_id, s, None, now);
                return raise(deps, alert, now).await;
            }
            QualityDecision::Resolve => {
                let Some(stored) = active else {
                    return Ok(Raised::Ignored);
                };
                let alert_id = stored.item.id.clone();
                let mut next = stored.item;
                next.state = AlertState::Resolved;
                next.updated_at = now;
                next.resolved = Some(Resolved {
                    by: None,
                    at: now,
                    reason: Resolution::Recovered,
                    superseded_by: None,
                    recovered_to: Some(s.to_rating),
                });
                match deps.alerts.update(&next, &stored.rev).await {
                    Ok(()) => return Ok(Raised::Resolved { alert_id }),
                    Err(StoreError::Conflict) if tries < 3 => continue,
                    Err(e) => return Err(e),
                }
            }
        }
    }
}

async fn raise(deps: &RaiseDeps<'_>, mut alert: Alert, now: i64) -> Result<Raised, StoreError> {
    let ws = alert.workspace_id.clone();
    let mut superseded: Vec<Stored<Alert>> = Vec::new();
    if let Some(active) = deps.alerts.active(&ws, &alert.dedupe_key()).await? {
        if active.item.same_fact(&alert) {
            let mut joined = active.item.clone();
            joined.repeats += 1;
            joined.updated_at = now;
            let change = JoinAlert {
                signal_id: alert.signal_id.clone(),
                alert: Stored {
                    item: joined,
                    rev: active.rev,
                },
            };
            return match deps.alerts.join(&change).await {
                Ok(()) => Ok(Raised::Joined {
                    alert_id: active.item.id,
                }),
                // Another delivery of the same signal won the race.
                Err(StoreError::Conflict) => Ok(Raised::Duplicate),
                Err(e) => Err(e),
            };
        }
        superseded.push(active);
    }
    for key in alert.supersedes_keys() {
        if let Some(active) = deps.alerts.active(&ws, &key).await? {
            superseded.push(active);
        }
    }
    let superseded: Vec<Stored<Alert>> = superseded
        .into_iter()
        .map(|s| Stored {
            item: supersede(s.item, &alert.id, now),
            rev: s.rev,
        })
        .collect();

    alert.playbook_version = version_for_new(deps.playbooks, &alert).await?;
    let thresholds = effective_thresholds(deps.thresholds, &ws).await?;
    let deliveries: Vec<Delivery> = if delivers(&alert, &thresholds) {
        let channels = deps.channels.channels(&ws).await?;
        route(&alert, &channels)
            .into_iter()
            .map(|c| Delivery::pending(&ws, &alert.id, &c.id, c.kind, now))
            .collect()
    } else {
        vec![]
    };
    let change = OpenAlert {
        alert: alert.clone(),
        deliveries: deliveries.clone(),
        superseded: superseded.clone(),
    };
    // `Conflict`: a concurrent delivery of the same signal (or of a signal
    // about the same Template) won; SNS retries this one, which then joins
    // or drops.
    deps.alerts.open(&change).await?;
    Ok(Raised::Opened {
        alert,
        deliveries,
        superseded: superseded.into_iter().map(|s| s.item.id).collect(),
    })
}

fn supersede(mut old: Alert, by: &str, now: i64) -> Alert {
    old.state = AlertState::Resolved;
    old.updated_at = now;
    old.resolved = Some(Resolved {
        by: None,
        at: now,
        reason: Resolution::Superseded,
        superseded_by: Some(by.to_owned()),
        recovered_to: None,
    });
    old
}
