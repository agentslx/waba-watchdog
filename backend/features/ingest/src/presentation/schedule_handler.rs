//! Scheduled jobs of the `ingest` Lambda (EventBridge Scheduler,
//! `{"schedule": "<job>"}`):
//!
//! - `poll-templates` (daily) and `poll-templates-month-end` (every 6h on
//!   days 24-31, polls only in the last 5 days of the month): every
//!   connected WABA's Templates -> `observation.template_state`.
//!
//! WABAs Meta did not answer for count as `poll_error`; a storage or bus
//! failure counts as `job_error` and fails the run (retried; idempotent).

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::HandlerError;
use infra_health::{HealthCounters, counters};
use infra_runtime::{ScheduleEvent, ScheduleHandler};

use crate::domain::repositories::{
    FeatureFlags, HealthRecorder, MetaGraph, ObservationPublisher, ObservationRepository,
    PollTargets,
};
use crate::domain::usecases::poll_templates::{PollPorts, poll_due, poll_templates};

pub struct Jobs {
    pub targets: Arc<dyn PollTargets>,
    pub graph: Arc<dyn MetaGraph>,
    pub observations: Arc<dyn ObservationRepository>,
    pub publisher: Arc<dyn ObservationPublisher>,
    pub flags: Arc<dyn FeatureFlags>,
    pub health: HealthCounters,
    /// Connection health per WABA (last poll, last error).
    pub signals: Arc<dyn HealthRecorder>,
    pub clock: SharedClock,
}

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        let now = self.clock.now();
        match poll_due(&event.name, now) {
            None => {
                tracing::warn!(job = %event.name, "unknown scheduled job ignored");
                Ok(())
            }
            Some(false) => Ok(()),
            Some(true) => {
                let ports = PollPorts {
                    targets: self.targets.as_ref(),
                    graph: self.graph.as_ref(),
                    observations: self.observations.as_ref(),
                    publisher: self.publisher.as_ref(),
                    flags: self.flags.as_ref(),
                    health: self.signals.as_ref(),
                };
                match poll_templates(&ports, now).await {
                    Ok(r) => {
                        if r.failed > 0 {
                            self.health
                                .incr(counters::POLL_ERROR, i64::try_from(r.failed).unwrap_or(1))
                                .await;
                        }
                        tracing::info!(
                            polled = r.polled,
                            skipped = r.skipped,
                            failed = r.failed,
                            published = r.published,
                            "Template poll run"
                        );
                        Ok(())
                    }
                    Err(e) => {
                        self.health.incr(counters::JOB_ERROR, 1).await;
                        Err(e.into())
                    }
                }
            }
        }
    }
}
