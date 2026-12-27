//! Discount Codes (CONTEXT.md): created by an admin, held by the payment
//! provider (Paddle is the source of truth, ADR-0006), redeemed at checkout.
//! `billing` keeps a copy for the admin list only; checkout always asks the
//! provider. Never listed publicly.

use shared_entities::entitlements::PlanId;

use crate::domain::entities::overrides::Admin;
use crate::domain::entities::plan::self_serve;
use crate::domain::entities::subscription::Cycle;

pub const MAX_CODE_LEN: usize = 32;
pub const MAX_DESCRIPTION_LEN: usize = 500;
pub const MAX_REGIONS_NOTE_LEN: usize = 200;
/// Same bound as override reasons.
pub const MAX_REASON_LEN: usize = 500;

/// How much a discount takes off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscountValue {
    /// Whole percent, 1..=100.
    Percent(u32),
    /// Fixed amount in cents of `currency` (admin-made codes: USD).
    Flat { cents: u64, currency: String },
}

impl DiscountValue {
    /// Kind names on the wire, in storage and in the audit log.
    pub const PERCENTAGE: &'static str = "percentage";
    pub const FLAT: &'static str = "flat";

    pub fn kind(&self) -> &'static str {
        match self {
            DiscountValue::Percent(_) => Self::PERCENTAGE,
            DiscountValue::Flat { .. } => Self::FLAT,
        }
    }
}

/// A Plan and billing cycle a discount applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlanCycle {
    pub plan: PlanId,
    pub cycle: Cycle,
}

/// The terms of a discount as written to the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountTerms {
    /// Uppercase letters and digits. `None` only for the founding-member
    /// offer (applied by id, never typed).
    pub code: Option<String>,
    /// Internal, never shown to buyers.
    pub description: String,
    pub value: DiscountValue,
    /// Empty = every Plan and cycle.
    pub plans: Vec<PlanCycle>,
    /// Unix seconds; `None` = never.
    pub expires_at: Option<i64>,
    /// Total redemptions; `None` = unlimited.
    pub usage_limit: Option<u32>,
    /// `false`: first payment only.
    pub recur: bool,
    /// With `recur`: billing periods; `None` = every renewal (for life).
    pub recurring_intervals: Option<u32>,
    /// Internal note on intended regions (the provider cannot restrict by
    /// country; regional prices are ticket 34).
    pub regions_note: Option<String>,
}

/// A discount as the provider holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discount {
    /// Provider id (`dsc_...`).
    pub id: String,
    pub terms: DiscountTerms,
    /// Expired by an admin (provider status `archived`).
    pub archived: bool,
    /// Completed purchases that used it (counted by the provider).
    pub times_used: u32,
    /// Unix seconds.
    pub created_at: i64,
    pub updated_at: i64,
}

/// What the admin list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscountStatus {
    Active,
    /// Expired by an admin, or past `expires_at`.
    Expired,
    /// `usage_limit` reached.
    UsedUp,
}

impl DiscountStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DiscountStatus::Active => "active",
            DiscountStatus::Expired => "expired",
            DiscountStatus::UsedUp => "used_up",
        }
    }
}

/// Why a code cannot be used for a checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RedeemError {
    /// Unknown, malformed, or not a typed code.
    #[error("discount code invalid")]
    Invalid,
    #[error("discount code expired")]
    Expired,
    #[error("discount code used up")]
    UsedUp,
    /// Not valid for this Plan or billing cycle.
    #[error("discount code not applicable")]
    NotApplicable,
}

impl Discount {
    pub fn status(&self, now: i64) -> DiscountStatus {
        if self.archived || self.terms.expires_at.is_some_and(|t| t <= now) {
            DiscountStatus::Expired
        } else if self.terms.usage_limit.is_some_and(|l| self.times_used >= l) {
            DiscountStatus::UsedUp
        } else {
            DiscountStatus::Active
        }
    }

    /// Checks that a buyer may use this discount for `plan`/`cycle` at `now`.
    pub fn redeemable(&self, plan: PlanId, cycle: Cycle, now: i64) -> Result<(), RedeemError> {
        match self.status(now) {
            DiscountStatus::Expired => return Err(RedeemError::Expired),
            DiscountStatus::UsedUp => return Err(RedeemError::UsedUp),
            DiscountStatus::Active => {}
        }
        let plans = &self.terms.plans;
        if !plans.is_empty() && !plans.contains(&PlanCycle { plan, cycle }) {
            return Err(RedeemError::NotApplicable);
        }
        Ok(())
    }
}

/// The local copy for display: the provider's discount plus who made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountRecord {
    pub discount: Discount,
    /// `None`: not made through the admin portal (seen at the provider).
    pub created_by: Option<Admin>,
}

/// Normalizes what a buyer typed: trimmed, uppercase. `None` when empty.
pub fn normalize_code(input: &str) -> Option<String> {
    let code = input.trim().to_ascii_uppercase();
    (!code.is_empty()).then_some(code)
}

pub fn valid_code(code: &str) -> bool {
    (1..=MAX_CODE_LEN).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Admin input for a Discount Code, before checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscountInput {
    pub code: String,
    pub description: Option<String>,
    pub value: DiscountValue,
    pub plans: Vec<PlanCycle>,
    pub expires_at: Option<i64>,
    pub usage_limit: Option<u32>,
    pub recur: bool,
    pub recurring_intervals: Option<u32>,
    pub regions_note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    #[error("invalid code")]
    Code,
    #[error("invalid amount")]
    Amount,
    #[error("invalid expiry")]
    Expiry,
    #[error("invalid plans")]
    Plans,
    #[error("invalid usage limit")]
    UsageLimit,
    /// Description or regions note too long, or bad recurring intervals.
    #[error("invalid discount")]
    Shape,
}

fn trimmed(s: Option<String>, max: usize) -> Result<Option<String>, InputError> {
    match s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        Some(s) if s.chars().count() > max => Err(InputError::Shape),
        other => Ok(other),
    }
}

impl DiscountInput {
    /// Checks and normalizes the input into provider terms. `times_used` is
    /// the current count on an edit (a limit below it is refused).
    pub fn into_terms(self, now: i64, times_used: u32) -> Result<DiscountTerms, InputError> {
        let code = normalize_code(&self.code)
            .filter(|c| valid_code(c))
            .ok_or(InputError::Code)?;
        match &self.value {
            DiscountValue::Percent(p) if (1..=100).contains(p) => {}
            DiscountValue::Flat { cents, currency } if *cents > 0 && currency == "USD" => {}
            _ => return Err(InputError::Amount),
        }
        if self.expires_at.is_some_and(|t| t <= now) {
            return Err(InputError::Expiry);
        }
        let mut plans = Vec::new();
        for p in self.plans {
            if !self_serve(p.plan) {
                return Err(InputError::Plans);
            }
            if !plans.contains(&p) {
                plans.push(p);
            }
        }
        if self.usage_limit.is_some_and(|l| l == 0 || l < times_used) {
            return Err(InputError::UsageLimit);
        }
        if self.recurring_intervals == Some(0) {
            return Err(InputError::Shape);
        }
        let description = trimmed(self.description, MAX_DESCRIPTION_LEN)?
            .unwrap_or_else(|| format!("Discount Code {code}"));
        Ok(DiscountTerms {
            code: Some(code),
            description,
            value: self.value,
            plans,
            expires_at: self.expires_at,
            usage_limit: self.usage_limit,
            recur: self.recur,
            recurring_intervals: if self.recur {
                self.recurring_intervals
            } else {
                None
            },
            regions_note: trimmed(self.regions_note, MAX_REGIONS_NOTE_LEN)?,
        })
    }
}
