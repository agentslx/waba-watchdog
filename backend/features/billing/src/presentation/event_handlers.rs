//! Non-HTTP entry points of the `billing` Lambda.
//!
//! - SNS `workspace.created` -> start the Pro trial (re-announced on
//!   redelivery with the same event id).
//! - SNS `lint.ai_usage` (from `templates`) -> AI Lints of the month in the
//!   usage view (`GET /billing` `usage.llm_lints`), once per event id.
//! - SNS `regional_band.countries` (from `ingest`) -> newest countries of
//!   the monitored Phone Numbers (Regional Band); older snapshots ignored.
//! - Schedule `end-expired-trials` -> close ended trials (back to Free).
//! - Schedule `end-expired-overrides` -> remove expired admin overrides.

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_health::{HealthCounters, counters};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::lint::{self, AiLintUsage};
use shared_entities::regional_band::{self, BandCountries};
use shared_entities::workspace::{self, WorkspaceCreated};

use crate::domain::usecases::end_expired_overrides::end_expired_overrides;
use crate::domain::usecases::end_expired_trials::end_expired_trials;
use crate::domain::usecases::start_trial::{Announce, start_trial};
use crate::presentation::lambda_handler::AppState;

/// Job name of the trial expiry schedule (Scheduler input
/// `{"schedule": "end-expired-trials"}`; hourly is enough).
pub const END_EXPIRED_TRIALS_JOB: &str = "end-expired-trials";
/// Job name of the override expiry schedule (Scheduler input
/// `{"schedule": "end-expired-overrides"}`; hourly is enough).
pub const END_EXPIRED_OVERRIDES_JOB: &str = "end-expired-overrides";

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
        } else if e.event_type == lint::event_types::AI_LINT_USAGE && e.version == lint::VERSION {
            let u: AiLintUsage = e.decode()?;
            self.state
                .usage
                .add_llm_lints(
                    &u.workspace_id,
                    &u.period,
                    u.delta,
                    &u.event_id,
                    self.state.clock.now(),
                )
                .await?;
        } else if e.event_type == regional_band::event_types::BAND_COUNTRIES
            && e.version == regional_band::VERSION
        {
            let c: BandCountries = e.decode()?;
            self.state.band_countries.save_if_newer(&c).await?;
        }
        Ok(())
    }
}

pub struct Jobs {
    pub state: AppState,
    /// Failed runs count as `job_error` on the system health view.
    pub health: HealthCounters,
}

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        let now = self.state.clock.now();
        let (plans, publisher) = (self.state.plans.as_ref(), self.state.publisher.as_ref());
        let result = match event.name.as_str() {
            END_EXPIRED_TRIALS_JOB => end_expired_trials(now, plans, publisher)
                .await
                .map(|closed| tracing::info!(closed, "trial expiry run")),
            END_EXPIRED_OVERRIDES_JOB => end_expired_overrides(now, plans, publisher)
                .await
                .map(|done| tracing::info!(done, "override expiry run")),
            other => {
                tracing::warn!(job = other, "unknown scheduled job ignored");
                Ok(())
            }
        };
        if result.is_err() {
            self.health.incr(counters::JOB_ERROR, 1).await;
        }
        Ok(result?)
    }
}
