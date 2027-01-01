//! One Template reading (from `observation.template_state`) -> stored
//! state, a revision (snapshot) per change, and Reclassification signals.
//!
//! At-least-once: signals are published before the state is written. A
//! crash in between means the redelivered reading detects the same change
//! again and publishes the same signals with the same ids (consumers drop
//! repeats). Concurrent writers race on the revision (put-if-absent): the
//! loser reads again and finds nothing new. Then the category state
//! Observation `(template_id, category, correct_category)` is recorded,
//! first writer wins.

use shared_entities::cost_impact::CostImpactUnknown;
use shared_entities::reclassification::ReclassificationDetected;

use crate::domain::entities::template_state::{Detection, ObservedTemplate};
use crate::domain::repositories::{ReclassificationPublisher, StoreError, TemplateStateRepository};
use crate::domain::usecases::detect_reclassification::detect;
use crate::domain::usecases::template_analytics::{CostImpactOutcome, CostPorts, cost_impact_of};

/// Retries when another delivery wrote the same revision first.
const SAVE_RETRIES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// Nothing new for this Template.
    Unchanged,
    /// A new revision; the signals that were published.
    Changed(Box<Detection>),
}

pub fn signal(workspace_id: &str, d: &Detection) -> Vec<ReclassificationDetected> {
    d.signals
        .iter()
        .map(|s| ReclassificationDetected {
            workspace_id: workspace_id.to_owned(),
            waba_id: d.record.waba_id.clone(),
            template_id: d.record.template_id.clone(),
            template_name: d.record.name.clone(),
            language: d.record.language.clone(),
            kind: s.kind,
            from_category: s.from.clone(),
            to_category: s.to.clone(),
            applies_at: s.applies_at,
            detected_at: d.record.observed_at,
            revision: d.record.revision,
            first_seen: d.first_seen,
            cost_impact: None,
            cost_impact_unknown: None,
        })
        .collect()
}

/// Signals of a detection with the cost impact computed when volume and a
/// Rate Card gap are known; the signals also say which fact was missing
/// when it is not (best effort: a read failure leaves it unknown).
async fn signal_with_cost(
    cost: &CostPorts<'_>,
    workspace_id: &str,
    d: &Detection,
) -> Vec<ReclassificationDetected> {
    let mut out = signal(workspace_id, d);
    for s in &mut out {
        match cost_impact_of(
            cost,
            workspace_id,
            &s.waba_id,
            &s.template_id,
            s.from_category.as_deref(),
            &s.to_category,
            s.detected_at,
        )
        .await
        {
            Ok(CostImpactOutcome::Known(impact)) => s.cost_impact = Some(impact),
            Ok(CostImpactOutcome::VolumeUnknown) => {
                s.cost_impact_unknown = Some(CostImpactUnknown::Volume)
            }
            Ok(CostImpactOutcome::GapUnknown) => {
                s.cost_impact_unknown = Some(CostImpactUnknown::Gap)
            }
            Err(e) => tracing::warn!(error = %e, "cost impact not computed"),
        }
    }
    out
}

pub async fn record_template_state(
    states: &dyn TemplateStateRepository,
    publisher: &dyn ReclassificationPublisher,
    cost: &CostPorts<'_>,
    workspace_id: &str,
    observed: &ObservedTemplate,
    now: i64,
) -> Result<Recorded, StoreError> {
    let mut outcome = Recorded::Unchanged;
    for attempt in 0..SAVE_RETRIES {
        let current = states.get(workspace_id, &observed.template_id).await?;
        let Some(detection) = detect(current.as_ref(), observed) else {
            break;
        };
        for s in signal_with_cost(cost, workspace_id, &detection).await {
            publisher.publish(&s).await?;
        }
        match states.save(workspace_id, &detection).await {
            Ok(()) => {
                outcome = Recorded::Changed(Box::new(detection));
                break;
            }
            Err(StoreError::Conflict) if attempt + 1 < SAVE_RETRIES => continue,
            Err(e) => return Err(e),
        }
    }
    states.note_observation(workspace_id, observed, now).await?;
    Ok(outcome)
}
