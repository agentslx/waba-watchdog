//! Feature flags over the shared flag reader (`infra-flags`, cached).

use std::sync::Arc;

use async_trait::async_trait;
use infra_flags::Flags;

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
    async fn enabled(&self, name: &str, workspace_id: &str) -> bool {
        self.flags.enabled(name, Some(workspace_id)).await
    }
}
