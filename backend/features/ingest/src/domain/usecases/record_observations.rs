//! Stored webhook payload -> new Observations on the bus, each fact once.
//!
//! Per Observation: conditional put of its natural key (first writer
//! wins), then publish. If publish fails the key is forgotten and the
//! error returned, so the caller can make Meta retry: facts already
//! published stay deduped, the failed one and the rest go out on retry.

use shared_entities::observation::Observation;

use crate::domain::entities::observation_scope::{ObservationScope, RecordOutcome};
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RecordReport {
    pub published: usize,
    pub duplicates: usize,
    pub skipped: usize,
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
        ..Default::default()
    };
    for observation in &normalized.observations {
        match observations.record_once(&scope, observation).await? {
            RecordOutcome::Duplicate => report.duplicates += 1,
            RecordOutcome::New => {
                publish(&scope, observation, observations, publisher).await?;
                report.published += 1;
            }
        }
    }
    Ok(report)
}

async fn publish(
    scope: &ObservationScope,
    observation: &Observation,
    observations: &dyn ObservationRepository,
    publisher: &dyn ObservationPublisher,
) -> Result<(), RecordError> {
    let Err(err) = publisher.publish(scope, observation).await else {
        return Ok(());
    };
    if let Err(forget) = observations.forget(scope, observation).await {
        tracing::error!(error = %forget, "observation key not released after publish failure");
    }
    Err(err.into())
}
