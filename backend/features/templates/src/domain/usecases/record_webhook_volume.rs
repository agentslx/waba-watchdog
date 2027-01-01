//! Webhook volume: counts one delivered message that carried a Template id
//! once per `wamid`. The store makes one counting attempt atomic (seen row
//! + daily +1 in one transaction).
//!
//! Deliveries race on the same daily row. When another writer moved it,
//! the attempt answers [`VolumeAttempt::Conflict`] and is retried. After
//! [`WRITE_RETRIES`] conflicts the write gives up with
//! [`StoreError::Conflict`]: the event bus retries the whole event, so the
//! message stays uncounted until one attempt succeeds — never silently
//! dropped, never double counted.

use crate::domain::repositories::{StoreError, TemplateAnalyticsStore, VolumeAttempt};

/// Counting attempts before the event is handed back to the bus.
pub const WRITE_RETRIES: usize = 4;

/// Counts one delivered message once per `wamid`. `Ok(true)` = this call
/// counted it; `Ok(false)` = it was counted before; `Err(Conflict)` =
/// retried out (the bus redelivers the event, uncounted).
#[allow(clippy::too_many_arguments)]
pub async fn record_webhook_volume(
    store: &dyn TemplateAnalyticsStore,
    workspace_id: &str,
    waba_id: &str,
    template_id: &str,
    wamid: &str,
    date: &str,
    at: i64,
) -> Result<bool, StoreError> {
    for _ in 0..WRITE_RETRIES {
        match store
            .try_record_webhook_volume(workspace_id, waba_id, template_id, wamid, date, at)
            .await?
        {
            VolumeAttempt::Counted => return Ok(true),
            // Another writer counted the same wamid first.
            VolumeAttempt::Duplicate => return Ok(false),
            // Another writer moved the daily row; try once more.
            VolumeAttempt::Conflict => continue,
        }
    }
    tracing::warn!(
        waba_id,
        "webhook volume write retried out; the event returns to the bus uncounted"
    );
    Err(StoreError::Conflict)
}
