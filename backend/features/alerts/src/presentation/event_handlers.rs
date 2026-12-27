//! Non-HTTP entry points of the `alerts` Lambda.
//!
//! SNS (Alert-worthy signals):
//! - `reclassification.detected` v1 (from `templates`) -> open, join or
//!   drop the Alert (`raise_alert`), then one delivery attempt per new
//!   Delivery right away. Ignored while the `alerts` flag is off for the
//!   Workspace. `Err` (storage) = SNS retry; a failed send is not an error
//!   (the outbox retries it).
//!
//! Schedule:
//! - `deliver-alerts` (every 5 minutes) -> due outbox Deliveries (retries,
//!   and first attempts a crash interrupted).

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::flag_catalog::ALERTS;
use shared_entities::reclassification::{self, ReclassificationDetected};

use crate::domain::usecases::deliver::{deliver_all, deliver_due};
use crate::domain::usecases::raise_alert::{Raised, raise_reclassification};
use crate::presentation::lambda_handler::AppState;

/// Schedule name of the outbox run.
pub const DELIVER_ALERTS: &str = "deliver-alerts";
/// Deliveries per scheduled run.
const RUN_LIMIT: usize = 200;

pub struct OnAlertsEvent {
    pub state: AppState,
}

#[async_trait]
impl EventHandler for OnAlertsEvent {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == reclassification::event_types::RECLASSIFICATION_DETECTED
            && e.version == reclassification::VERSION
        {
            let s: ReclassificationDetected = e.decode()?;
            if !self.state.flags.enabled(ALERTS, &s.workspace_id).await {
                return Ok(());
            }
            let now = self.state.clock.now();
            // Stable id from templates; the payload's own id if the envelope
            // carries none.
            let signal_id = if e.id.is_empty() {
                s.event_id()
            } else {
                e.id.clone()
            };
            let raised =
                raise_reclassification(&self.state.raise_deps(), &signal_id, &s, now).await?;
            if let Raised::Opened { deliveries, .. } = raised {
                // Best effort: whatever fails here stays in the outbox.
                if let Err(err) = deliver_all(&self.state.deliver_deps(), &deliveries, now).await {
                    tracing::warn!(error = %err, "first Alert delivery attempt not recorded");
                }
            }
        }
        Ok(())
    }
}

pub struct AlertJobs {
    pub state: AppState,
}

#[async_trait]
impl ScheduleHandler for AlertJobs {
    async fn handle(&self, e: ScheduleEvent) -> Result<(), HandlerError> {
        if e.name == DELIVER_ALERTS {
            let run = deliver_due(
                &self.state.deliver_deps(),
                self.state.clock.now(),
                RUN_LIMIT,
            )
            .await?;
            tracing::info!(
                sent = run.sent,
                retrying = run.retrying,
                failed = run.failed,
                skipped = run.skipped,
                "Alert outbox run"
            );
        }
        Ok(())
    }
}
