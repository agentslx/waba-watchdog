//! Feature flags over the shared flag reader (`infra-flags`, cached).

use std::sync::Arc;

use async_trait::async_trait;
use infra_flags::Flags;

use crate::domain::entities::workspace::WorkspaceId;
use crate::domain::repositories::FeatureFlags;

pub struct SharedFeatureFlags {
    flags: Arc<Flags>,
}

impl SharedFeatureFlags {
    pub fn new(flags: Arc<Flags>) -> Self {
        Self { flags }
    }
}

#[async_trait]
impl FeatureFlags for SharedFeatureFlags {
    async fn client_features(&self, workspace_id: &WorkspaceId) -> Vec<(&'static str, bool)> {
        self.flags
            .all(Some(workspace_id.as_str()))
            .await
            .into_iter()
            .filter(|(def, _)| def.client_visible)
            .map(|(def, on)| (def.name, on))
            .collect()
    }
}
