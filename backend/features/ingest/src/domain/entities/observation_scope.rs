//! Where an Observation came from (ingest side). The Observation types
//! themselves are shared: `shared_entities::observation`.

/// Observation dedupe keys are kept 7 days (Meta retries up to 7 days).
pub const OBSERVATION_DEDUPE_RETENTION_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationScope {
    pub workspace_id: String,
    pub connection_id: String,
    /// Unix seconds the webhook arrived.
    pub received_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    New,
    /// Same natural key already recorded in this Workspace.
    Duplicate,
}
