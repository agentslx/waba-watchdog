//! `WorkspaceEvents` over the event bus (ADR-0003).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus};
use shared_entities::workspace::{VERSION, WorkspaceCreated, event_types};

use crate::domain::repositories::{StorageError, WorkspaceEvents};

pub struct BusWorkspaceEvents {
    bus: Arc<dyn EventBus>,
}

impl BusWorkspaceEvents {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl WorkspaceEvents for BusWorkspaceEvents {
    async fn workspace_created(&self, event: &WorkspaceCreated) -> Result<(), StorageError> {
        let envelope = Envelope::new(
            event_types::WORKSPACE_CREATED,
            VERSION,
            event.created_at,
            event,
        )
        .map_err(|e| StorageError(e.to_string()))?
        .with_id(format!("workspace.created:{}", event.workspace_id))
        .workspace(&event.workspace_id);
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| StorageError(e.to_string()))
    }
}
