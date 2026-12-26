//! `EntitlementsPublisher` over the event bus (ADR-0003).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus};
use shared_entities::entitlements::{EntitlementsChanged, VERSION, event_types};

use crate::domain::repositories::{EntitlementsPublisher, StorageError};

pub struct BusEntitlementsPublisher {
    bus: Arc<dyn EventBus>,
}

impl BusEntitlementsPublisher {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

/// Stable per change: `entitlements.changed:<workspace>:<changed_at>`.
pub fn event_id(change: &EntitlementsChanged) -> String {
    format!(
        "{}:{}:{}",
        event_types::ENTITLEMENTS_CHANGED,
        change.workspace_id,
        change.changed_at
    )
}

#[async_trait]
impl EntitlementsPublisher for BusEntitlementsPublisher {
    async fn publish(&self, change: &EntitlementsChanged) -> Result<(), StorageError> {
        let envelope = Envelope::new(
            event_types::ENTITLEMENTS_CHANGED,
            VERSION,
            change.changed_at,
            change,
        )
        .map_err(|e| StorageError(e.to_string()))?
        .with_id(event_id(change))
        .workspace(&change.workspace_id);
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| StorageError(e.to_string()))
    }
}
