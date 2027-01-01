//! Non-HTTP entry points of the `spend` Lambda.
//!
//! - SNS `observation.message_status` v2 (from `ingest`) -> per-message
//!   billing state and the Estimated Spend counters. Errors return
//!   `HandlerError` so SNS retries; the handler is idempotent (bill once).
//! - Schedule `update-fx` (daily, ticket 30) -> fetch today's ECB rates once
//!   and store them globally (idempotent; skip when the date is stored).

use std::sync::Arc;

use async_trait::async_trait;
use infra_clock::SharedClock;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::{ScheduleEvent, ScheduleHandler};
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
            let now = self.state.clock.now();
            let budgets = self.state.budget_deps();
            record_message_status(
                self.state.spend.as_ref(),
                self.state.pricing.as_ref(),
                self.state.workspaces.as_ref(),
                &book,
                &budgets,
                &workspace_id,
                &status,
                now,
            )
            .await?;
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
