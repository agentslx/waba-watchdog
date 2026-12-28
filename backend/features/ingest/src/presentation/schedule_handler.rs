//! Scheduled jobs of the `ingest` Lambda (EventBridge Scheduler,
//! `{"schedule": "<job>"}`), and its one SNS subscription:
//!
//! - `poll-templates` (daily) and `poll-templates-month-end` (every 6h on
//!   days 24-31, polls only in the last 5 days of the month): every
//!   connected WABA's Templates -> `observation.template_state`. The daily
//!   job is the Safety Poll (never skipped); the month-end job is a
//!   routine poll that skips push-mode WABAs covered by webhooks.
//! - `poll-quality` (hourly, ticket 27): every connected WABA's Phone
//!   Numbers -> Quality Rating state, `phone_quality.changed` on a
//!   downgrade / recovery. The 04:00 UTC run is the Safety Poll; the others
//!   skip push-mode WABAs covered by quality webhooks.
//! - SNS `observation.phone_quality_update` (published by this Lambda's
//!   webhook path): re-reads that WABA's Phone Numbers at once (Meta's
//!   payload carries no rating).
//!
//! WABAs Meta did not answer for count as `poll_error`; a storage or bus
//! failure counts as `job_error` and fails the run (retried; idempotent).

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_health::{HealthCounters, counters};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::observation::{self, PhoneQualityUpdate, event_types};

use crate::domain::repositories::{
    CoverageWatermarks, FeatureFlags, HealthReader, HealthRecorder, MetaGraph,
    ObservationPublisher, ObservationRepository, PhoneQualityStore, PollTargets, QualitySignals,
};
use crate::domain::usecases::poll_quality::{
    POLL_QUALITY_JOB, QualityPorts, poll_quality, quality_run, refresh_after_push,
};
use crate::domain::usecases::poll_templates::{PollPorts, poll_due, poll_run, poll_templates};

pub struct Jobs {
    pub targets: Arc<dyn PollTargets>,
    pub graph: Arc<dyn MetaGraph>,
    pub observations: Arc<dyn ObservationRepository>,
    pub publisher: Arc<dyn ObservationPublisher>,
    pub flags: Arc<dyn FeatureFlags>,
    pub health: HealthCounters,
    /// Connection health per WABA (last poll, last error).
    pub signals: Arc<dyn HealthRecorder>,
    /// Push health per WABA (routine poll skip rule).
    pub health_reader: Arc<dyn HealthReader>,
    pub coverage: Arc<dyn CoverageWatermarks>,
    /// Quality Rating state per Phone Number (ticket 27).
    pub quality: Arc<dyn PhoneQualityStore>,
    /// `phone_quality.changed` publisher.
    pub quality_signals: Arc<dyn QualitySignals>,
    pub clock: SharedClock,
}

impl Jobs {
    fn quality_ports(&self) -> QualityPorts<'_> {
        QualityPorts {
            targets: self.targets.as_ref(),
            graph: self.graph.as_ref(),
            store: self.quality.as_ref(),
            signals: self.quality_signals.as_ref(),
            flags: self.flags.as_ref(),
            health: self.signals.as_ref(),
            health_reader: self.health_reader.as_ref(),
            coverage: self.coverage.as_ref(),
        }
    }

    async fn run_quality(&self, now: i64) -> Result<(), HandlerError> {
        match poll_quality(&self.quality_ports(), quality_run(now), now).await {
            Ok(r) => {
                if r.failed > 0 {
                    self.health
                        .incr(counters::POLL_ERROR, i64::try_from(r.failed).unwrap_or(1))
                        .await;
                }
                tracing::info!(
                    polled = r.polled,
                    skipped = r.skipped,
                    covered = r.covered,
                    failed = r.failed,
                    signals = r.signals,
                    "quality poll run"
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

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        let now = self.clock.now();
        if event.name == POLL_QUALITY_JOB {
            return self.run_quality(now).await;
        }
        match poll_due(&event.name, now).zip(poll_run(&event.name)) {
            None => {
                tracing::warn!(job = %event.name, "unknown scheduled job ignored");
                Ok(())
            }
            Some((false, _)) => Ok(()),
            Some((true, run)) => {
                let ports = PollPorts {
                    targets: self.targets.as_ref(),
                    graph: self.graph.as_ref(),
                    observations: self.observations.as_ref(),
                    publisher: self.publisher.as_ref(),
                    flags: self.flags.as_ref(),
                    health: self.signals.as_ref(),
                    health_reader: self.health_reader.as_ref(),
                    coverage: self.coverage.as_ref(),
                };
                match poll_templates(&ports, run, now).await {
                    Ok(r) => {
                        if r.failed > 0 {
                            self.health
                                .incr(counters::POLL_ERROR, i64::try_from(r.failed).unwrap_or(1))
                                .await;
                        }
                        tracing::info!(
                            polled = r.polled,
                            skipped = r.skipped,
                            covered = r.covered,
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

/// SNS handler: a pushed `phone_number_quality_update` -> read the WABA's
/// Phone Numbers now. `Err` (storage, bus) = SNS retry; a Meta failure is
/// not an error (recorded in health; the next poll catches up).
pub struct OnQualityPush {
    pub jobs: Arc<Jobs>,
}

#[async_trait]
impl EventHandler for OnQualityPush {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type != event_types::PHONE_QUALITY_UPDATE || e.version != observation::VERSION {
            return Ok(());
        }
        let update: PhoneQualityUpdate = e.decode()?;
        let Some(connection_id) = e.connection_id.as_deref() else {
            return Ok(());
        };
        let now = self.jobs.clock.now();
        let read = refresh_after_push(
            &self.jobs.quality_ports(),
            connection_id,
            &update.waba_id,
            now,
        )
        .await?;
        tracing::info!(waba_id = %update.waba_id, event = %update.event, read, "quality push refresh");
        Ok(())
    }
}
