//! Workspace lifecycle events, published by `workspace`. Other domains
//! depend on this schema, never on the `workspace` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `workspace.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::WorkspaceCreated`]. Envelope id `workspace.created:<id>`
    /// (stable: consumers drop redeliveries), scoped to the Workspace.
    pub const WORKSPACE_CREATED: &str = "workspace.created";
    /// Payload [`super::CurrencySuggested`]. Envelope id
    /// `workspace.currency_suggested:<source id>`, scoped to the Workspace.
    pub const CURRENCY_SUGGESTED: &str = "workspace.currency_suggested";
}

/// A new Workspace with its first (owner) Member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCreated {
    pub workspace_id: String,
    pub owner_user_id: String,
    /// Unix seconds.
    pub created_at: i64,
}

/// A default Workspace Currency proposed by another domain (e.g. the Meta
/// currency of the first connected WABA). `workspace` applies it only while
/// the Workspace still has its initial default; a currency the user chose,
/// or an earlier suggestion, is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrencySuggested {
    pub workspace_id: String,
    /// ISO 4217 code as the source reported it (validated by `workspace`).
    pub currency: String,
    /// Unix seconds.
    pub suggested_at: i64,
}
