//! Non-HTTP entry points of the `spend` Lambda.
//!
//! - SNS `observation.message_status` v2 (from `ingest`) -> per-message
//!   billing state and the Estimated Spend counters. A failed status with
//!   error 131049 (Frequency-Cap Failure) also counts in its WABA's 15-minute
//!   window and publishes `frequency_cap.counted` (ticket 33). Errors return
//!   `HandlerError` so SNS retries; the handler is idempotent (bill once,
//!   count once).
//! - Schedule `update-fx` (daily, ticket 30) -> fetch today's ECB rates once
//!   and store them globally (idempotent; skip when the date is stored).

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
use shared_entities::frequency_cap::{self, FrequencyCapCounted};
use shared_entities::observation::{self, MessageStatus};

use crate::domain::repositories::{FxRateRepository, FxRateSource};
use crate::domain::usecases::fx::{UPDATE_FX_JOB, update_daily_fx, utc_date};
use crate::domain::usecases::record_message_status::record_message_status;
use crate::presentation::lambda_handler::AppState;

pub struct OnSpendEvent {
    pub state: AppState,
}

#[async_trait]
impl EventHandler for OnSpendEvent {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == observation::event_types::MESSAGE_STATUS
            && e.version == observation::VERSION
        {
            let Some(workspace_id) = e.workspace_id.clone() else {
                tracing::warn!("message status without Workspace ignored");
                return Ok(());
            };
            let status: MessageStatus = e.decode()?;
            let book = self.state.rate_card_book().await?;
            record_message_status(
                self.state.spend.as_ref(),
                self.state.pricing.as_ref(),
                self.state.workspaces.as_ref(),
                &book,
                &workspace_id,
                &status,
            )
            .await?;
            if status.is_frequency_cap_failure() {
                self.count_frequency_cap(&workspace_id, &status).await?;
            }
        }
        Ok(())
    }
}

impl OnSpendEvent {
    async fn count_frequency_cap(
        &self,
        workspace_id: &str,
        status: &MessageStatus,
    ) -> Result<(), HandlerError> {
        let Some(count) = self
            .state
            .frequency_cap
            .count_failure(
                workspace_id,
                &status.waba_id,
                &status.wamid,
                status.timestamp,
            )
            .await?
        else {
            return Ok(());
        };
        let counted = FrequencyCapCounted {
            workspace_id: workspace_id.to_owned(),
            waba_id: status.waba_id.clone(),
            occurred_at: status.timestamp,
            window_start: frequency_cap::window_start(status.timestamp),
            window_minutes: frequency_cap::WINDOW_MINUTES as u32,
            count,
        };
        let envelope = Envelope::new(
            frequency_cap::event_types::FREQUENCY_CAP_COUNTED,
            frequency_cap::VERSION,
            status.timestamp,
            &counted,
        )?
        .with_id(frequency_cap::failed_event_id(
            workspace_id,
            &status.waba_id,
            &status.wamid,
        ))
        .workspace(workspace_id);
        if let Err(err) = self.state.bus.publish(&envelope).await {
            // Let an SNS retry count this message again.
            let _ = self
                .state
                .frequency_cap
                .forget_failure(workspace_id, &status.wamid)
                .await;
            return Err(Box::new(err));
        }
        Ok(())
    }
}

pub struct SpendJobs {
    pub fx_rates: Arc<dyn FxRateRepository>,
    pub fx_source: Arc<dyn FxRateSource>,
    pub clock: SharedClock,
}

#[async_trait]
impl ScheduleHandler for SpendJobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        if event.name != UPDATE_FX_JOB {
            tracing::warn!(job = %event.name, "unknown scheduled job ignored");
            return Ok(());
        }
        let date = utc_date(self.clock.now());
        match update_daily_fx(self.fx_rates.as_ref(), self.fx_source.as_ref(), &date).await {
            Ok(run) => {
                tracing::info!(date = %run.date, stored = run.stored, "daily FX update run");
                Ok(())
            }
            Err(e) => {
                tracing::error!(error = %e, "daily FX update failed");
                Err(e.into())
            }
        }
    }
}
