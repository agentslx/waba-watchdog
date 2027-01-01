//! Scheduled job of the `templates` Lambda:
//! - `poll-template-analytics` (daily): consented WABAs' per-Template
//!   daily volume from Meta (`template_analytics`, batches of at most 10
//!   Template ids), watermark-aware. Workspaces without consent never
//!   reach Meta. A failed Meta call leaves the watermark unchanged.

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::HandlerError;
use infra_runtime::{ScheduleEvent, ScheduleHandler};

use crate::domain::repositories::{
    AnalyticsConsentRepository, FeatureFlags, TemplateAnalyticsGraph, TemplateAnalyticsStore,
    TemplateAnalyticsTargets,
};
use crate::domain::usecases::template_analytics::{
    POLL_TEMPLATE_ANALYTICS_JOB, PollPorts, poll_template_analytics,
};

pub struct AnalyticsJobs {
    pub targets: Arc<dyn TemplateAnalyticsTargets>,
    pub graph: Arc<dyn TemplateAnalyticsGraph>,
    pub consents: Arc<dyn AnalyticsConsentRepository>,
    pub store: Arc<dyn TemplateAnalyticsStore>,
    pub flags: Arc<dyn FeatureFlags>,
    pub clock: SharedClock,
}

#[async_trait]
impl ScheduleHandler for AnalyticsJobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        if event.name != POLL_TEMPLATE_ANALYTICS_JOB {
            tracing::warn!(job = %event.name, "unknown scheduled job ignored");
            return Ok(());
        }
        let ports = PollPorts {
            targets: self.targets.as_ref(),
            graph: self.graph.as_ref(),
            consents: self.consents.as_ref(),
            store: self.store.as_ref(),
            flags: self.flags.as_ref(),
        };
        match poll_template_analytics(&ports, self.clock.now()).await {
            Ok(r) => {
                tracing::info!(
                    polled = r.polled,
                    skipped = r.skipped,
                    covered = r.covered,
                    failed = r.failed,
                    calls = r.calls,
                    "template_analytics poll run"
                );
                Ok(())
            }
            Err(e) => {
                tracing::error!(error = %e, "template_analytics poll failed");
                Err(e.into())
            }
        }
    }
}
