//! Ports towards the `workspace` feature: the caller's Membership (its read
//! model `workspace::directory`, tables owned by `workspace`) and the
//! currency suggestion (`workspace.currency_suggested` on the event bus).

use std::sync::Arc;

use async_trait::async_trait;
use infra_event_bus::{Envelope, EventBus};
use shared_entities::workspace::{CurrencySuggested, VERSION, event_types};
use workspace::directory::{Directory, DirectoryError};

use crate::domain::repositories::{
    CurrencySuggestions, Membership, Memberships, PublishError, RepositoryError,
};

/// Role that manages a Workspace (owner; more roles later).
const OWNER: &str = "owner";

pub struct DirectoryMemberships {
    directory: Directory,
}

impl DirectoryMemberships {
    pub fn new(directory: Directory) -> Self {
        Self { directory }
    }
}

#[async_trait]
impl Memberships for DirectoryMemberships {
    async fn of_user(&self, user_id: &str) -> Result<Option<Membership>, RepositoryError> {
        let members = self
            .directory
            .memberships(user_id)
            .await
            .map_err(|e: DirectoryError| RepositoryError(e.to_string()))?;
        // One Workspace per user today; prefer one the user owns.
        let member = members.iter().find(|m| m.role == OWNER).or(members.first());
        Ok(member.map(|m| Membership {
            workspace_id: m.workspace_id.clone(),
            can_manage: m.role == OWNER,
        }))
    }
}

pub struct BusCurrencySuggestions {
    bus: Arc<dyn EventBus>,
}

impl BusCurrencySuggestions {
    pub fn new(bus: Arc<dyn EventBus>) -> Self {
        Self { bus }
    }
}

#[async_trait]
impl CurrencySuggestions for BusCurrencySuggestions {
    async fn suggest(
        &self,
        workspace_id: &str,
        connection_id: &str,
        currency: &str,
        now: i64,
    ) -> Result<(), PublishError> {
        let payload = CurrencySuggested {
            workspace_id: workspace_id.to_owned(),
            currency: currency.to_owned(),
            suggested_at: now,
        };
        let envelope = Envelope::new(event_types::CURRENCY_SUGGESTED, VERSION, now, &payload)
            .map_err(|e| PublishError(e.to_string()))?
            .with_id(format!("workspace.currency_suggested:{connection_id}"))
            .workspace(workspace_id)
            .connection(connection_id);
        self.bus
            .publish(&envelope)
            .await
            .map_err(|e| PublishError(e.to_string()))
    }
}
