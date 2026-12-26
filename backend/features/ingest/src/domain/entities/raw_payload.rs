//! An accepted (signature-checked) webhook body, message content stripped.

/// Raw payloads are kept 30 days.
pub const RAW_PAYLOAD_RETENTION_SECS: i64 = 30 * 24 * 3600;
/// Whole-payload dedupe keys are kept 7 days (Meta retries for up to 7 days).
pub const DEDUPE_RETENTION_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPayload {
    pub connection_id: String,
    pub workspace_id: String,
    /// Hex SHA-256 of the original body bytes (before sanitizing): the
    /// whole-payload dedupe key.
    pub sha256: String,
    /// Sanitized body: metadata only, no message content
    /// (`usecases::sanitize_webhook`).
    pub body: String,
    /// Unix seconds.
    pub received_at: i64,
}

/// Result of storing a payload with first-writer-wins dedupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOutcome {
    Stored,
    /// Same body already accepted for this connection: not stored again.
    Duplicate,
}
