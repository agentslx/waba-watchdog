//! Non-HTTP entry point of the `spend` Lambda (SNS):
//! `observation.message_status` v2 (from `ingest`) -> per-message billing
//! state and the Estimated Spend counters. Errors return `HandlerError` so
//! SNS retries; the handler is idempotent (bill once).

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::observation::{self, MessageStatus};

use crate::domain::usecases::rate_cards::load_book;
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
            let book = load_book(self.state.rate_cards.as_ref()).await?;
            record_message_status(
                self.state.spend.as_ref(),
                self.state.workspaces.as_ref(),
                &book,
                &workspace_id,
                &status,
            )
            .await?;
        }
        Ok(())
    }
}
