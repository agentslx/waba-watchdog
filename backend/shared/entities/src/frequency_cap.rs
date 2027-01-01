//! Frequency-Cap Failure counts, published by `spend` after it counts one
//! failed status with Meta's 131049 error in its WABA's 15-minute window
//! (consumed by `alerts`, ticket 33). Other domains depend on this schema,
//! never on the `spend` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `frequency_cap.*` event type.
pub const VERSION: u32 = 1;

/// Default window length used by the counter buckets (minutes).
pub const WINDOW_MINUTES: i64 = 15;
/// Default window length in seconds.
pub const WINDOW_SECONDS: i64 = WINDOW_MINUTES * 60;

/// Start (Unix seconds) of the fixed window bucket that contains `at`.
/// Buckets are aligned to the Unix epoch in UTC, so every service computes
/// the same bucket for the same status.
pub fn window_start(at: i64) -> i64 {
    at.div_euclid(WINDOW_SECONDS) * WINDOW_SECONDS
}

pub mod event_types {
    /// Payload [`super::FrequencyCapCounted`]. Envelope id = one stable id
    /// per counted failed message (see [`super::failed_event_id`]).
    pub const FREQUENCY_CAP_COUNTED: &str = "frequency_cap.counted";
}

/// One Frequency-Cap Failure counted in its WABA's current window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyCapCounted {
    pub workspace_id: String,
    pub waba_id: String,
    /// Unix seconds when the failed status happened (Status timestamp).
    pub occurred_at: i64,
    /// Start of the fixed window bucket (Unix seconds).
    pub window_start: i64,
    /// Window length in minutes (currently [`super::WINDOW_MINUTES`]).
    pub window_minutes: u32,
    /// Failures in this WABA and window after this one was counted.
    pub count: i64,
}

impl FrequencyCapCounted {
    /// Fallback stable id when the publisher did not set an envelope id
    /// (the publisher uses [`super::failed_event_id`] with the message id).
    pub fn event_id(&self) -> String {
        format!(
            "frequency_cap:{}:{}:{}:{}",
            self.workspace_id, self.waba_id, self.window_start, self.count
        )
    }
}

/// Stable event id of one failed message (the `wamid` is already the
/// pseudonym from `ingest`; compare for equality only).
pub fn failed_event_id(workspace_id: &str, waba_id: &str, wamid: &str) -> String {
    format!("frequency_cap:{workspace_id}:{waba_id}:{wamid}")
}
