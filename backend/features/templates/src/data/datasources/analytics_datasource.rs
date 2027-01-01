//! Tables of per-template analytics (ticket 38).
//!
//! - `template_analytics_consent`: explicit consent per WABA (kept forever).
//! - `template_analytics_daily`: daily per-Template sent/delivered volume
//!   from Meta's `template_analytics` (key `<ws>` / `<template>#<date>`).
//! - `template_webhook_volume_daily`: delivered message statuses that
//!   carried a Template id (same key shape).
//! - `template_webhook_volume_seen`: one row per `wamid` counted (TTL 35d),
//!   so duplicate statuses never count twice.
//! - `coverage_watermark`: the `template_analytics` poll watermark (kind
//!   `template_analytics`, writer `poll`; same row shape as ingest/spend).
//! - Mirrors of ingest/spend tables read by the poller/cost impact:
//!   `connected_waba`, `meta_app_connection`, `rate_card_version`, `fx_rate`.

use std::collections::BTreeMap;

use infra_cipher::Sealed;
use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

pub const ALL_WABAS: Index = Index::new("all_wabas");
pub const ALL_WABAS_PARTITION: &str = "all";
pub const WATERMARK_KIND: &str = "template_analytics";
pub const WATERMARK_WRITER: &str = "poll";
const RATE_CARDS_PARTITION: &str = "rate_card";
const FX_PARTITION: &str = "fx_rate";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateAnalyticsConsentRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub connection_id: String,
    pub consented_by_id: String,
    pub consented_by_email: String,
    pub consented_at: i64,
}

impl Entity for TemplateAnalyticsConsentRow {
    const TABLE: &'static str = "template_analytics_consent";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.waba_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateAnalyticsDailyRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub template_id: String,
    /// `YYYY-MM-DD` (UTC).
    pub date: String,
    pub sent: i64,
    pub delivered: i64,
}

impl TemplateAnalyticsDailyRow {
    pub fn key_of(workspace_id: &str, template_id: &str, date: &str) -> Key {
        Key::new(workspace_id, format!("{template_id}#{date}"))
    }
}

impl Entity for TemplateAnalyticsDailyRow {
    const TABLE: &'static str = "template_analytics_daily";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.template_id, &self.date)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateWebhookVolumeDailyRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub template_id: String,
    pub date: String,
    pub delivered: i64,
}

impl TemplateWebhookVolumeDailyRow {
    pub fn key_of(workspace_id: &str, template_id: &str, date: &str) -> Key {
        Key::new(workspace_id, format!("{template_id}#{date}"))
    }
}

impl Entity for TemplateWebhookVolumeDailyRow {
    const TABLE: &'static str = "template_webhook_volume_daily";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.template_id, &self.date)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateWebhookVolumeSeenRow {
    pub workspace_id: String,
    pub wamid: String,
    pub expires_at: i64,
}

impl Entity for TemplateWebhookVolumeSeenRow {
    const TABLE: &'static str = "template_webhook_volume_seen";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.wamid)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsWatermarkRow {
    pub waba_id: String,
    pub kind: String,
    pub writer: String,
    pub source: String,
    pub at: i64,
    #[serde(default)]
    pub last_event_at: Option<i64>,
}

impl AnalyticsWatermarkRow {
    pub fn key_of(waba_id: &str) -> Key {
        Key::new(waba_id, format!("{WATERMARK_KIND}#{WATERMARK_WRITER}"))
    }
}

impl Entity for AnalyticsWatermarkRow {
    const TABLE: &'static str = "coverage_watermark";

    fn key(&self) -> Key {
        Self::key_of(&self.waba_id)
    }
}

fn default_mode() -> String {
    "webhook".to_owned()
}

/// Mirror of ingest's `connected_waba` row (only fields analytics needs).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedWabaTargetRow {
    pub connection_id: String,
    pub waba_id: String,
    pub workspace_id: String,
    #[serde(default)]
    pub currency: Option<String>,
}

impl Entity for ConnectedWabaTargetRow {
    const TABLE: &'static str = "connected_waba";
    const INDEXES: &'static [Index] = &[ALL_WABAS];

    fn key(&self) -> Key {
        Key::new(&self.connection_id, &self.waba_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        (*index == ALL_WABAS).then(|| Key::new(ALL_WABAS_PARTITION, &self.waba_id))
    }
}

/// Mirror of ingest's `meta_app_connection` row (token sealed with AAD
/// `[workspace_id, connection_id, "system_user_token"]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaAppConnectionTargetRow {
    pub connection_id: String,
    pub workspace_id: String,
    #[serde(default = "default_mode")]
    pub data_mode: String,
    #[serde(default)]
    pub system_user_token: Option<Sealed>,
}

impl Entity for MetaAppConnectionTargetRow {
    const TABLE: &'static str = "meta_app_connection";

    fn key(&self) -> Key {
        Key::single(&self.connection_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateMarketRow {
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub marketing: Option<i64>,
    #[serde(default)]
    pub utility: Option<i64>,
    #[serde(default)]
    pub authentication: Option<i64>,
    #[serde(default)]
    pub authentication_international: Option<i64>,
}

/// Mirror of spend's `rate_card_version` row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateCardSnapshotRow {
    pub id: String,
    pub effective_from: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub uploaded_at: i64,
    #[serde(default)]
    pub markets: Vec<RateMarketRow>,
}

impl Entity for RateCardSnapshotRow {
    const TABLE: &'static str = "rate_card_version";

    fn key(&self) -> Key {
        Key::new(RATE_CARDS_PARTITION, &self.id)
    }
}

/// Mirror of spend's `fx_rate` row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FxSnapshotRow {
    pub date: String,
    pub rates: BTreeMap<String, String>,
}

impl Entity for FxSnapshotRow {
    const TABLE: &'static str = "fx_rate";

    fn key(&self) -> Key {
        Key::new(FX_PARTITION, &self.date)
    }
}
