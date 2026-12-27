//! Workspace lifecycle events, published by `workspace`. Other domains
//! depend on this schema, never on the `workspace` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `workspace.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::WorkspaceCreated`]. Envelope id `workspace.created:<id>`
    /// (stable: consumers drop redeliveries), scoped to the Workspace.
    pub const WORKSPACE_CREATED: &str = "workspace.created";
}

/// A new Workspace with its first (owner) Member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCreated {
    pub workspace_id: String,
    pub owner_user_id: String,
    /// Unix seconds.
    pub created_at: i64,
}
