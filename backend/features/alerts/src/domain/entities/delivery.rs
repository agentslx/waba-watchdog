//! Outbox: one Delivery per (Alert, Channel), written in the same
//! transaction as the Alert, then sent. A failed send is retried with
//! backoff ([`next_attempt`]); after [`MAX_ATTEMPTS`] or a permanent error
//! the Delivery is `failed` and the Alert shows it.

use serde::{Deserialize, Serialize};

use crate::domain::entities::channel::ChannelKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    /// Waiting for its first or next attempt (`next_attempt_at`).
    Pending,
    Delivered,
    /// Gave up: permanent error, or [`MAX_ATTEMPTS`] retryable ones.
    Failed,
    /// Not sent: the Alert was resolved first, or the Channel is gone.
    Skipped,
}

impl DeliveryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub workspace_id: String,
    pub alert_id: String,
    pub channel_id: String,
    pub channel_kind: ChannelKind,
    pub status: DeliveryStatus,
    /// Attempts made so far (a claimed attempt counts when it ends).
    pub attempts: u32,
    /// Pending only: due time (also the lease end while an attempt runs).
    pub next_attempt_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub delivered_at: Option<i64>,
    /// Last failure reason (never carries addresses or tokens).
    pub last_error: Option<String>,
    /// Language the texts were rendered in (last attempt).
    pub locale: Option<String>,
}

impl Delivery {
    pub fn pending(
        workspace_id: &str,
        alert_id: &str,
        channel_id: &str,
        kind: ChannelKind,
        now: i64,
    ) -> Self {
        Delivery {
            workspace_id: workspace_id.to_owned(),
            alert_id: alert_id.to_owned(),
            channel_id: channel_id.to_owned(),
            channel_kind: kind,
            status: DeliveryStatus::Pending,
            attempts: 0,
            next_attempt_at: Some(now),
            last_attempt_at: None,
            delivered_at: None,
            last_error: None,
            locale: None,
        }
    }

    pub fn is_due(&self, now: i64) -> bool {
        self.status == DeliveryStatus::Pending && self.next_attempt_at.is_some_and(|t| t <= now)
    }
}

/// Attempts before a Delivery fails for good (about 9 hours in total).
pub const MAX_ATTEMPTS: u32 = 6;
/// Wait after the n-th failed attempt (1-based), in seconds.
const BACKOFF: [i64; 5] = [60, 5 * 60, 30 * 60, 2 * 3600, 6 * 3600];
/// Longest `retry_after` honored; a Channel asking for more waits this.
const MAX_RETRY_AFTER: i64 = 6 * 3600;
/// How long one claimed attempt may run before another runner may retry
/// it (a crash mid-send is retried after this).
pub const LEASE_SECS: i64 = 120;

/// Outcome of one send attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered,
    Retryable {
        reason: String,
        retry_after: Option<i64>,
    },
    Permanent {
        reason: String,
    },
}

/// Next due time after `attempts` failed attempts, or `None` to give up.
/// A Channel's `retry_after` (seconds) is honored when longer, capped.
pub fn next_attempt(attempts: u32, now: i64, retry_after: Option<i64>) -> Option<i64> {
    if attempts >= MAX_ATTEMPTS || attempts == 0 {
        return None;
    }
    let base = BACKOFF[(attempts as usize - 1).min(BACKOFF.len() - 1)];
    let wait = retry_after.map_or(base, |r| r.clamp(base, MAX_RETRY_AFTER.max(base)));
    Some(now + wait)
}

/// The Delivery after one attempt that started at `now` (`attempts`
/// counted, status and due time set).
pub fn after_attempt(mut d: Delivery, outcome: SendOutcome, locale: &str, now: i64) -> Delivery {
    d.attempts += 1;
    d.last_attempt_at = Some(now);
    d.locale = Some(locale.to_owned());
    match outcome {
        SendOutcome::Delivered => {
            d.status = DeliveryStatus::Delivered;
            d.delivered_at = Some(now);
            d.next_attempt_at = None;
            d.last_error = None;
        }
        SendOutcome::Retryable {
            reason,
            retry_after,
        } => {
            d.last_error = Some(reason);
            match next_attempt(d.attempts, now, retry_after) {
                Some(at) => d.next_attempt_at = Some(at),
                None => {
                    d.status = DeliveryStatus::Failed;
                    d.next_attempt_at = None;
                }
            }
        }
        SendOutcome::Permanent { reason } => {
            d.status = DeliveryStatus::Failed;
            d.next_attempt_at = None;
            d.last_error = Some(reason);
        }
    }
    d
}
