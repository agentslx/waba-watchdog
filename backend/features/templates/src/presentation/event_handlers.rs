//! Non-HTTP entry point of the `templates` Lambda: SNS
//! `entitlements.changed` (from billing) -> local Entitlements copy (the
//! monthly Lint Entitlement).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::entitlements::{self, EntitlementsChanged};

use crate::domain::repositories::EntitlementsRepository;

pub struct OnEntitlementsChanged {
    pub entitlements: Arc<dyn EntitlementsRepository>,
}

#[async_trait]
impl EventHandler for OnEntitlementsChanged {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == entitlements::event_types::ENTITLEMENTS_CHANGED
            && e.version == entitlements::VERSION
        {
            let change: EntitlementsChanged = e.decode()?;
            self.entitlements.record(&change).await?;
        }
        Ok(())
    }
}
