//! Per-message billing state (ticket 29).
//!
//! One record per `wamid` per Workspace, kept for 35 days. It remembers the
//! pricing Meta reported on any status and, once the message is billed on its
//! first billable `delivered`/`read`, the final [`Outcome`].

use shared_entities::observation::{MessageStatus, MessageStatusKind, Pricing};

/// Retention of a per-message billing record, from its first status.
pub const BILLING_STATE_TTL_DAYS: i64 = 35;
const SECONDS_PER_DAY: i64 = 86_400;

/// Meta's pricing fields we use (`category` and the post-2026-10-01
/// `type`/`subtype`). The deprecated `billable` flag is never kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PricingInfo {
    pub category: Option<String>,
    pub pricing_type: Option<String>,
    pub subtype: Option<String>,
}

impl PricingInfo {
    pub fn from_meta(p: &Pricing) -> Self {
        Self {
            category: p.category.clone(),
            pricing_type: p.pricing_type.clone(),
            subtype: p.subtype.clone(),
        }
    }

    /// Keeps the older remembered value for any field the new status omits.
    pub fn merge(old: Option<&PricingInfo>, new: Option<&PricingInfo>) -> Option<PricingInfo> {
        match (old, new) {
            (None, None) => None,
            (Some(o), None) => Some(o.clone()),
            (None, Some(n)) => Some(n.clone()),
            (Some(o), Some(n)) => Some(PricingInfo {
                category: n.category.clone().or_else(|| o.category.clone()),
                pricing_type: n.pricing_type.clone().or_else(|| o.pricing_type.clone()),
                subtype: n.subtype.clone().or_else(|| o.subtype.clone()),
            }),
        }
    }
}

/// One status Observation input, built from a [`MessageStatus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEvent {
    pub waba_id: String,
    pub phone_number_id: Option<String>,
    pub wamid: String,
    pub status: MessageStatusKind,
    pub timestamp: i64,
    pub recipient_country: Option<String>,
    pub pricing: Option<PricingInfo>,
}

impl StatusEvent {
    pub fn from_status(s: &MessageStatus) -> Self {
        Self {
            waba_id: s.waba_id.clone(),
            phone_number_id: s.phone_number_id.clone(),
            wamid: s.wamid.clone(),
            status: s.status,
            timestamp: s.timestamp,
            recipient_country: s.recipient_country.clone(),
            pricing: s.pricing.as_ref().map(PricingInfo::from_meta),
        }
    }
}

/// Final billing decision of one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Priced {
        micros: i64,
        currency: String,
        market: String,
        category: String,
        rate_card_id: String,
    },
    /// A Service message inside the monthly free tier.
    Free {
        market: Option<String>,
    },
    /// A free entry point message: not billable.
    NotBillable,
    Unpriced {
        reason: String,
    },
}

/// Stored billing state of one `wamid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBilling {
    pub wamid: String,
    pub waba_id: String,
    pub phone_number_id: Option<String>,
    pub recipient_country: Option<String>,
    pub pricing: Option<PricingInfo>,
    /// Earliest status timestamp seen for this `wamid` (Unix seconds).
    pub first_seen_at: i64,
    /// Final once set (bill once).
    pub outcome: Option<Outcome>,
}

impl MessageBilling {
    /// Unix seconds when the record expires (35 days after first seen).
    pub fn expires_at(&self) -> i64 {
        self.first_seen_at + BILLING_STATE_TTL_DAYS * SECONDS_PER_DAY
    }

    pub fn with_outcome(&self, outcome: Outcome) -> Self {
        let mut next = self.clone();
        next.outcome = Some(outcome);
        next
    }
}
