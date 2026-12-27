//! Webhook payload -> new Observations on the bus.
//!
//! Delivery is at-least-once (publish-then-mark): per Observation, skip it
//! if its natural key is already marked, else publish, then mark. A crash
//! or a publish error between publish and mark only means the fact is
//! published again on Meta's retry, with the same stable envelope id, so
//! consumers drop the repeat by event id. Facts are never lost: nothing is
//! marked before it was published.

use crate::domain::entities::coverage_watermark::{DataKind, pushed_kinds};
use crate::domain::entities::observation_scope::ObservationScope;
use crate::domain::entities::raw_payload::RawPayload;
use crate::domain::repositories::{
    ObservationPublisher, ObservationRepository, PublishError, RepositoryError,
};
use crate::domain::usecases::normalize_webhook::normalize;

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    #[error(transparent)]
    Publish(#[from] PublishError),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecordReport {
    pub published: usize,
    pub duplicates: usize,
    pub skipped: usize,
    /// (WABA, kind, latest event time) of the Coverage Watermark kinds in
    /// the payload (new or duplicate facts alike).
    pub pushed: Vec<(String, DataKind, i64)>,
}

pub async fn record_observations(
    payload: &RawPayload,
    observations: &dyn ObservationRepository,
    publisher: &dyn ObservationPublisher,
) -> Result<RecordReport, RecordError> {
    let normalized = normalize(&payload.body, payload.received_at);
    for reason in &normalized.skipped {
        tracing::info!(connection_id = %payload.connection_id, %reason, "webhook part ignored");
    }
    let scope = ObservationScope {
        workspace_id: payload.workspace_id.clone(),
        connection_id: payload.connection_id.clone(),
        received_at: payload.received_at,
    };
    let mut report = RecordReport {
        skipped: normalized.skipped.len(),
        pushed: pushed_kinds(&normalized.observations),
        ..Default::default()
    };
    for observation in &normalized.observations {
        if observations.is_published(&scope, observation).await? {
            report.duplicates += 1;
            continue;
        }
        publisher.publish(&scope, observation).await?;
        observations.mark_published(&scope, observation).await?;
        report.published += 1;
    }
    Ok(report)
}
