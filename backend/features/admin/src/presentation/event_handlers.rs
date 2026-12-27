//! Non-HTTP entry point of the `admin` Lambda: SNS `entitlements.changed`
//! (from billing) -> the local Plan copy shown in the Workspace list.

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use shared_entities::entitlements::{self, EntitlementsChanged};

use crate::domain::entities::directory::PlanCopy;
use crate::domain::repositories::PlanCopyRepository;

pub struct OnEntitlementsChanged {
    pub plans: Arc<dyn PlanCopyRepository>,
}

#[async_trait]
impl EventHandler for OnEntitlementsChanged {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        if e.event_type == entitlements::event_types::ENTITLEMENTS_CHANGED
            && e.version == entitlements::VERSION
        {
            let change: EntitlementsChanged = e.decode()?;
            self.plans
                .record(&PlanCopy {
                    workspace_id: change.workspace_id,
                    plan: change.plan,
                    trial_ends_at: change.trial_ends_at,
                    changed_at: change.changed_at,
                })
                .await?;
        }
        Ok(())
    }
}
