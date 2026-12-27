//! Non-HTTP entry point of the `workspace` Lambda (SNS):
//! `workspace.currency_suggested` -> default Workspace Currency.

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::workspace::{self, CurrencySuggested};

use crate::domain::entities::workspace::WorkspaceId;
use crate::domain::repositories::ProfileRepository;
use crate::domain::usecases::update_settings::apply_suggested_currency;

pub struct OnWorkspaceEvent {
    pub profiles: Arc<dyn ProfileRepository>,
}

#[async_trait]
impl EventHandler for OnWorkspaceEvent {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == workspace::event_types::CURRENCY_SUGGESTED
            && e.version == workspace::VERSION
        {
            let s: CurrencySuggested = e.decode()?;
            apply_suggested_currency(
                &WorkspaceId::new(s.workspace_id),
                &s.currency,
                self.profiles.as_ref(),
            )
            .await?;
        }
        Ok(())
    }
}
