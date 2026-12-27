//! Tables of the `billing` feature (tables API, ADR-0002).
//!
//! - `billing_plan`: Plan state per Workspace (key: workspace id). Sparse
//!   index `trials_by_end` holds only rows with a running trial, sorted by
//!   end time, for the expiry job.
//!   Holds the last provider Subscription snapshot (nested).
//! - `billing_webhook_event`: provider webhook ids already handled (dedupe),
//!   kept 30 days (TTL).
//!   Admin overrides live in the same row; sparse index
//!   `overrides_by_expiry` holds rows with an expiring override (expiry job).
//! - `billing_usage_gauges`: current counts per Workspace (WABAs, Phone
//!   Numbers, Members). Key: workspace id.
//! - `billing_usage_month`: monthly counters (monitored Estimated Spend,
//!   LLM Lints). Key: workspace id / `YYYY-MM`.
//!
//! - `billing_discount`: local copy of Discount Codes for the admin list
//!   (Paddle is the source of truth). Key: provider discount id. Index
//!   `discounts_by_created` (one partition, newest first by reverse query).
//! - `billing_founding_offer`: the founding-member offer (one row): provider
//!   discount id, limit, `claimed` seat counter (atomic add).
//! - `billing_founding_member`: one row per Workspace holding a founding
//!   seat; its conditional put makes a claim count once.
//! - `billing_band_countries`: newest countries of the Workspace's
//!   monitored Phone Numbers (Regional Band input, `regional_band.countries`
//!   events). Key: workspace id.
//!
//! Usage rows are written by later tickets (connect WABA, spend, lint) via
//! events; missing rows read as zero (Members as 1: the owner).

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

pub const TRIALS_BY_END: Index = Index::new("trials_by_end");
/// Single partition of `trials_by_end` (low volume: one row per running trial).
pub const TRIALS_PARTITION: &str = "running";
/// Sparse index of rows with an expiring override, by earliest expiry.
pub const OVERRIDES_BY_EXPIRY: Index = Index::new("overrides_by_expiry");
/// Single partition of `overrides_by_expiry` (low volume).
pub const OVERRIDES_PARTITION: &str = "expiring";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStateRow {
    pub workspace_id: String,
    /// Plan id (`free`, `pro`, ...).
    pub base_plan: String,
    pub trial_plan: Option<String>,
    pub trial_started_at: Option<i64>,
    pub trial_ends_at: Option<i64>,
    pub trial_ended_at: Option<i64>,
    pub changed_at: i64,
    /// `trial_started` | `trial_ended` | `plan_changed` | `override_changed`
    /// | `override_expired`.
    pub last_reason: String,
    #[serde(default)]
    pub subscription: Option<SubscriptionRow>,
    /// Admin overrides (rows written before ticket 12 have none).
    #[serde(default)]
    pub overrides: Vec<OverrideRow>,
    /// Earliest override expiry (sparse index `overrides_by_expiry`).
    #[serde(default)]
    pub override_expires_at: Option<i64>,
}

/// Provider Subscription snapshot (Paddle ids are strings).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubscriptionRow {
    pub id: String,
    pub customer_id: String,
    /// Plan id.
    pub plan: String,
    /// `monthly` | `annual`.
    pub cycle: String,
    /// `trialing` | `active` | `past_due` | `paused` | `canceled`.
    pub status: String,
    pub wabas: u32,
    pub current_period_ends_at: Option<i64>,
    pub cancel_at_period_end: bool,
    /// Provider event time, Unix ms.
    pub event_at_ms: i64,
}

/// How long a handled webhook id is remembered (provider retries stop well
/// before that).
pub const WEBHOOK_EVENT_RETENTION_SECS: i64 = 30 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookEventRow {
    pub event_id: String,
    pub received_at: i64,
}

impl Entity for WebhookEventRow {
    const TABLE: &'static str = "billing_webhook_event";
    fn key(&self) -> Key {
        Key::single(&self.event_id)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.received_at + WEBHOOK_EVENT_RETENTION_SECS)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverrideRow {
    /// `plan`, `limit.<name>`, `feature.<id>`.
    pub target: String,
    /// Plan id, limit (number | `"unlimited"` | `"custom"`) or boolean.
    pub value: serde_json::Value,
    pub reason: String,
    pub set_by_id: String,
    pub set_by_email: String,
    pub set_at: i64,
    pub expires_at: Option<i64>,
}

/// Sort key that orders by time as text (fixed width) and stays unique.
pub fn trial_end_sort(ends_at: i64, workspace_id: &str) -> String {
    format!("{ends_at:012}#{workspace_id}")
}

impl Entity for PlanStateRow {
    const TABLE: &'static str = "billing_plan";
    const INDEXES: &'static [Index] = &[TRIALS_BY_END, OVERRIDES_BY_EXPIRY];
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        let (partition, at) = if *index == TRIALS_BY_END {
            (TRIALS_PARTITION, self.trial_ends_at)
        } else if *index == OVERRIDES_BY_EXPIRY {
            (OVERRIDES_PARTITION, self.override_expires_at)
        } else {
            return None;
        };
        at.map(|at| Key::new(partition, trial_end_sort(at, &self.workspace_id)))
    }
}

pub fn plan_key(workspace_id: &str) -> Key {
    Key::single(workspace_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageGaugesRow {
    pub workspace_id: String,
    pub wabas: u64,
    pub phone_numbers: u64,
    pub members: u64,
}

impl Entity for UsageGaugesRow {
    const TABLE: &'static str = "billing_usage_gauges";
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthlyUsageRow {
    pub workspace_id: String,
    /// `YYYY-MM` (UTC).
    pub period: String,
    pub monitored_spend_usd_micros: i64,
    pub llm_lints: i64,
}

impl Entity for MonthlyUsageRow {
    const TABLE: &'static str = "billing_usage_month";
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.period)
    }
}

pub const DISCOUNTS_BY_CREATED: Index = Index::new("discounts_by_created");
/// Single partition of `discounts_by_created` (operator-made, low volume).
pub const DISCOUNTS_PARTITION: &str = "all";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscountRow {
    /// Provider id (`dsc_...`).
    pub id: String,
    pub code: Option<String>,
    pub description: String,
    /// `percentage` | `flat`.
    pub kind: String,
    pub percent: Option<u32>,
    pub amount_cents: Option<u64>,
    pub currency: Option<String>,
    /// `<plan>:<cycle>`, e.g. `pro:annual`. Empty = all.
    pub plans: Vec<String>,
    pub expires_at: Option<i64>,
    pub usage_limit: Option<u32>,
    pub times_used: u32,
    pub recur: bool,
    pub recurring_intervals: Option<u32>,
    pub regions_note: Option<String>,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub created_by_id: Option<String>,
    pub created_by_email: Option<String>,
}

impl Entity for DiscountRow {
    const TABLE: &'static str = "billing_discount";
    const INDEXES: &'static [Index] = &[DISCOUNTS_BY_CREATED];
    fn key(&self) -> Key {
        Key::single(&self.id)
    }
    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == DISCOUNTS_BY_CREATED).then(|| {
            Key::new(
                DISCOUNTS_PARTITION,
                format!("{:012}#{}", self.created_at, self.id),
            )
        })
    }
}

/// Key of the single founding offer row.
pub const FOUNDING_OFFER_ID: &str = "founding";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoundingOfferRow {
    /// Always [`FOUNDING_OFFER_ID`].
    pub id: String,
    pub discount_id: String,
    pub limit: u32,
    /// Seats claimed (atomic add).
    pub claimed: i64,
    pub set_up_at: i64,
}

impl Entity for FoundingOfferRow {
    const TABLE: &'static str = "billing_founding_offer";
    fn key(&self) -> Key {
        Key::single(&self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoundingMemberRow {
    pub workspace_id: String,
    /// Provider Subscription that claimed the seat.
    pub subscription_id: String,
    pub claimed_at: i64,
}

impl Entity for FoundingMemberRow {
    const TABLE: &'static str = "billing_founding_member";
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BandCountriesRow {
    pub workspace_id: String,
    /// ISO 3166-1 alpha-2, sorted.
    pub countries: Vec<String>,
    pub unknown_numbers: u32,
    pub phone_numbers: u32,
    /// Unix seconds of the snapshot (newest wins).
    pub as_of: i64,
}

impl Entity for BandCountriesRow {
    const TABLE: &'static str = "billing_band_countries";
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
}
