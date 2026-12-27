//! Event bus ports of the AI Lint review: the job (`lint.review_requested`,
//! consumed by this Lambda itself) and usage reports to billing
//! (`lint.ai_usage`).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus};
use shared_entities::lint::{self, AiLintUsage, LintReviewRequested, event_types};

use crate::domain::repositories::{AiLintUsageReporter, ReviewQueue, StoreError};

fn storage(e: impl std::fmt::Display) -> StoreError {
    StoreError::Storage(e.to_string())
}

#[derive(Clone)]
pub struct BusReviewQueue {
    bus: Arc<dyn EventBus>,
    /// Unix seconds for the envelope.
    clock: infra_clock::SharedClock,
}

impl BusReviewQueue {
    pub fn new(bus: Arc<dyn EventBus>, clock: infra_clock::SharedClock) -> Self {
        Self { bus, clock }
    }
}

#[async_trait]
impl ReviewQueue for BusReviewQueue {
    async fn enqueue(&self, workspace_id: &str, review_id: &str) -> Result<(), StoreError> {
        let job = LintReviewRequested {
            workspace_id: workspace_id.to_owned(),
            review_id: review_id.to_owned(),
        };
        let e = Envelope::new(
            event_types::LINT_REVIEW_REQUESTED,
            lint::VERSION,
            self.clock.now(),
            &job,
        )
        .map_err(storage)?
        .with_id(format!(
            "{}:{review_id}",
            event_types::LINT_REVIEW_REQUESTED
        ))
        .workspace(workspace_id);
        self.bus.publish(&e).await.map_err(storage)
    }
}

#[derive(Clone)]
pub struct BusAiLintUsageReporter {
    bus: Arc<dyn EventBus>,
    clock: infra_clock::SharedClock,
}

impl BusAiLintUsageReporter {
    pub fn new(bus: Arc<dyn EventBus>, clock: infra_clock::SharedClock) -> Self {
        Self { bus, clock }
    }
}

#[async_trait]
impl AiLintUsageReporter for BusAiLintUsageReporter {
    async fn report(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        event_id: &str,
    ) -> Result<(), StoreError> {
        let usage = AiLintUsage {
            workspace_id: workspace_id.to_owned(),
            period: period.to_owned(),
            delta,
            event_id: event_id.to_owned(),
        };
        let e = Envelope::new(
            event_types::AI_LINT_USAGE,
            lint::VERSION,
            self.clock.now(),
            &usage,
        )
        .map_err(storage)?
        .with_id(event_id)
        .workspace(workspace_id);
        self.bus.publish(&e).await.map_err(storage)
    }
}
