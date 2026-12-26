//! Founding-member offer (docs/research/pricing-strategy.md): the first 100
//! paying Workspaces on an annual Plan get 40% off for life.
//!
//! - One provider discount (40%, every renewal, annual prices only, no typed
//!   code) is set up once by an admin; checkout applies it by id.
//! - An annual checkout without a Discount Code gets it while fewer than
//!   [`FOUNDING_LIMIT`] Workspaces have claimed a seat, or when the
//!   Workspace already holds one (it is "for life").
//! - A seat is claimed when the provider reports a Subscription carrying the
//!   discount: once per Workspace (webhook retries and later updates do not
//!   count again). Checkouts opened before the 100th purchase completes can
//!   still finish, so `claimed` may pass the limit; it is the true count.

use crate::domain::entities::discount::{DiscountTerms, DiscountValue, PlanCycle};
use crate::domain::entities::plan::SELF_SERVE;
use crate::domain::entities::subscription::Cycle;

pub const FOUNDING_LIMIT: u32 = 100;
pub const FOUNDING_PERCENT_OFF: u32 = 40;

/// The offer once set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundingOffer {
    /// Provider discount id.
    pub discount_id: String,
    pub limit: u32,
    /// Workspaces that bought with it (may exceed `limit`, see module docs).
    pub claimed: u32,
}

impl FoundingOffer {
    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.claimed)
    }

    /// Whether a new annual checkout gets the founding price.
    pub fn applies(&self, cycle: Cycle, already_member: bool) -> bool {
        cycle == Cycle::Annual && (already_member || self.claimed < self.limit)
    }
}

/// Terms of the provider discount: 40% on every annual renewal of every
/// self-serve Plan. The provider usage limit is a second cap.
pub fn founding_terms() -> DiscountTerms {
    DiscountTerms {
        code: None,
        description: format!(
            "Founding member: {FOUNDING_PERCENT_OFF}% off annual Plans for life (first {FOUNDING_LIMIT} Workspaces)"
        ),
        value: DiscountValue::Percent(FOUNDING_PERCENT_OFF),
        plans: SELF_SERVE
            .iter()
            .map(|&plan| PlanCycle {
                plan,
                cycle: Cycle::Annual,
            })
            .collect(),
        expires_at: None,
        usage_limit: Some(FOUNDING_LIMIT),
        recur: true,
        recurring_intervals: None,
        regions_note: None,
    }
}
