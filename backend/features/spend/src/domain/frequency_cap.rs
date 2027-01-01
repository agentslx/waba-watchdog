//! Frequency-Cap Failure counting port (ticket 33). The counter lives in its
//! own tables, separate from the billing state and spend counters.

use async_trait::async_trait;

use crate::domain::repositories::RepoError;

/// Per-message failure marker and per-WABA window counter.
#[async_trait]
pub trait FrequencyCapStore: Send + Sync {
    /// Counts one failed message once. `Ok(None)` when this message was
    /// already counted (a redelivered status); `Ok(Some(count))` is the new
    /// count of the WABA's window after this failure.
    async fn count_failure(
        &self,
        workspace_id: &str,
        waba_id: &str,
        wamid: &str,
        at: i64,
    ) -> Result<Option<i64>, RepoError>;

    /// Removes the failure marker when the event could not be published, so
    /// an SNS retry counts the message again.
    async fn forget_failure(&self, workspace_id: &str, wamid: &str) -> Result<(), RepoError>;
}
