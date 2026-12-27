//! A Workspace's paid Subscription as last reported by the payment provider
//! (Paddle, ADR-0006). The provider is the source of truth; we keep the
//! newest snapshot by the provider's event time.

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::PlanId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cycle {
    Monthly,
    Annual,
}

impl Cycle {
    pub const ALL: [Cycle; 2] = [Cycle::Monthly, Cycle::Annual];

    /// Wire and storage form (same as serde).
    pub fn as_str(self) -> &'static str {
        match self {
            Cycle::Monthly => "monthly",
            Cycle::Annual => "annual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionStatus {
    Trialing,
    Active,
    /// A renewal payment failed; the provider retries. Access stays.
    PastDue,
    Paused,
    Canceled,
}

impl SubscriptionStatus {
    pub const ALL: [SubscriptionStatus; 5] = [
        SubscriptionStatus::Trialing,
        SubscriptionStatus::Active,
        SubscriptionStatus::PastDue,
        SubscriptionStatus::Paused,
        SubscriptionStatus::Canceled,
    ];

    /// Wire and storage form (same as serde).
    pub fn as_str(self) -> &'static str {
        match self {
            SubscriptionStatus::Trialing => "trialing",
            SubscriptionStatus::Active => "active",
            SubscriptionStatus::PastDue => "past_due",
            SubscriptionStatus::Paused => "paused",
            SubscriptionStatus::Canceled => "canceled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidSubscription {
    pub id: String,
    pub customer_id: String,
    pub plan: PlanId,
    pub cycle: Cycle,
    pub status: SubscriptionStatus,
    /// 1, or on Agency the total projects bought (included ones + extra).
    pub projects: u32,
    /// Unix seconds.
    pub current_period_ends_at: Option<i64>,
    pub cancel_at_period_end: bool,
    /// Provider time of the snapshot (Unix ms): newer wins.
    pub event_at_ms: i64,
}

impl PaidSubscription {
    /// Paying (or about to be retried): the Plan applies.
    pub fn grants_access(&self) -> bool {
        matches!(
            self.status,
            SubscriptionStatus::Trialing | SubscriptionStatus::Active | SubscriptionStatus::PastDue
        )
    }

    /// The same facts, ignoring when they were reported.
    pub fn same_as(&self, other: &PaidSubscription) -> bool {
        PaidSubscription {
            event_at_ms: 0,
            ..self.clone()
        } == PaidSubscription {
            event_at_ms: 0,
            ..other.clone()
        }
    }
}
