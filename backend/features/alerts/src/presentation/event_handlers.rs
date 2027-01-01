//! Non-HTTP entry points of the `alerts` Lambda.
//!
//! SNS (Alert-worthy signals):
//! - `reclassification.detected` v1 (from `templates`) -> open, join or
//!   drop the Alert (`raise_alert`), then one delivery attempt per new
//!   Delivery right away. Ignored while the `alerts` flag is off for the
//!   Workspace. `Err` (storage) = SNS retry; a failed send is not an error
//!   (the outbox retries it).
//! - `phone_quality.changed` v1 (from `ingest`, ticket 27) -> open, join,
//!   escalate or resolve (`recovered`) the Phone Number's quality Alert
//!   (`raise_quality`). Ignored while `alerts` or `quality_monitoring` is
//!   off for the Workspace.
//! - `frequency_cap.counted` v1 (from `spend`, ticket 33) -> open a
//!   Frequency-Cap spike Alert for the WABA when the window count reaches
//!   the Workspace threshold, with the cooldown in `raise_frequency_cap`.
//!   Ignored while `alerts` is off for the Workspace.
//!
//! Schedule:
//! - `deliver-alerts` (every 5 minutes) -> due outbox Deliveries (retries,
//!   and first attempts a crash interrupted).

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::budget::{self, BudgetThresholdReached};
use shared_entities::flag_catalog::{ALERTS, BUDGETS, QUALITY_MONITORING};
use shared_entities::frequency_cap::{self, FrequencyCapCounted};
use shared_entities::phone_quality::{self, PhoneQualityChanged};
use shared_entities::reclassification::{self, ReclassificationDetected};

use crate::domain::usecases::deliver::{deliver_all, deliver_due};
use crate::domain::usecases::raise_alert::{
    Raised, raise_budget, raise_frequency_cap, raise_quality, raise_reclassification,
};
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
            self.first_attempt(raised, now).await;
        } else if e.event_type == budget::event_types::BUDGET_THRESHOLD_REACHED
            && e.version == budget::VERSION
        {
            let s: BudgetThresholdReached = e.decode()?;
            if !self.state.flags.enabled(ALERTS, &s.workspace_id).await
                || !self.state.flags.enabled(BUDGETS, &s.workspace_id).await
            {
                return Ok(());
            }
            let now = self.state.clock.now();
            let signal_id = if e.id.is_empty() {
                s.event_id()
            } else {
                e.id.clone()
            };
            let raised = raise_budget(&self.state.raise_deps(), &signal_id, &s, now).await?;
            self.first_attempt(raised, now).await;
        } else if e.event_type == phone_quality::event_types::PHONE_QUALITY_CHANGED
            && e.version == phone_quality::VERSION
        {
            let s: PhoneQualityChanged = e.decode()?;
            if !self.state.flags.enabled(ALERTS, &s.workspace_id).await
                || !self
                    .state
                    .flags
                    .enabled(QUALITY_MONITORING, &s.workspace_id)
                    .await
            {
                return Ok(());
            }
            let now = self.state.clock.now();
            let signal_id = if e.id.is_empty() {
                s.event_id()
            } else {
                e.id.clone()
            };
            let raised = raise_quality(&self.state.raise_deps(), &signal_id, &s, now).await?;
            if let Raised::Resolved { alert_id } = &raised {
                tracing::info!(alert_id = %alert_id, "quality Alert resolved: rating recovered");
            }
            self.first_attempt(raised, now).await;
        } else if e.event_type == frequency_cap::event_types::FREQUENCY_CAP_COUNTED
            && e.version == frequency_cap::VERSION
        {
            let s: FrequencyCapCounted = e.decode()?;
            if !self.state.flags.enabled(ALERTS, &s.workspace_id).await {
                return Ok(());
            }
            let now = self.state.clock.now();
            let signal_id = if e.id.is_empty() {
                s.event_id()
            } else {
                e.id.clone()
            };
            let raised = raise_frequency_cap(&self.state.raise_deps(), &signal_id, &s, now).await?;
            self.first_attempt(raised, now).await;
        }
        Ok(())
    }
}

impl OnAlertsEvent {
    /// One delivery attempt per new Delivery right away (best effort:
    /// whatever fails here stays in the outbox).
    async fn first_attempt(&self, raised: Raised, now: i64) {
        if let Raised::Opened { deliveries, .. } = raised
            && let Err(err) = deliver_all(&self.state.deliver_deps(), &deliveries, now).await
        {
            tracing::warn!(error = %err, "first Alert delivery attempt not recorded");
        }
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
