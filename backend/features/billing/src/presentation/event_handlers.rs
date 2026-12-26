//! Non-HTTP entry points of the `billing` Lambda.
//!
//! - SNS `workspace.created` -> start the Pro trial (re-announced on
//!   redelivery with the same event id).
//! - Schedule `end-expired-trials` -> close ended trials (back to Free).

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::workspace::{self, WorkspaceCreated};

use crate::domain::usecases::end_expired_trials::end_expired_trials;
use crate::domain::usecases::start_trial::{Announce, start_trial};
use crate::presentation::lambda_handler::AppState;

/// Job name of the trial expiry schedule (Scheduler input
/// `{"schedule": "end-expired-trials"}`; hourly is enough).
pub const END_EXPIRED_TRIALS_JOB: &str = "end-expired-trials";

pub struct OnWorkspaceEvent {
    pub state: AppState,
}

#[async_trait]
impl EventHandler for OnWorkspaceEvent {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == workspace::event_types::WORKSPACE_CREATED
            && e.version == workspace::VERSION
        {
            let created: WorkspaceCreated = e.decode()?;
            start_trial(
                &created.workspace_id,
                created.created_at,
                self.state.plans.as_ref(),
                self.state.publisher.as_ref(),
                Announce::Always,
            )
            .await?;
        }
        Ok(())
    }
}

pub struct Jobs {
    pub state: AppState,
}

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        match event.name.as_str() {
            END_EXPIRED_TRIALS_JOB => {
                let closed = end_expired_trials(
                    self.state.clock.now(),
                    self.state.plans.as_ref(),
                    self.state.publisher.as_ref(),
                )
                .await?;
                tracing::info!(closed, "trial expiry run");
            }
            other => tracing::warn!(job = other, "unknown scheduled job ignored"),
        }
        Ok(())
    }
}
