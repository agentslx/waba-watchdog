//! Per-template analytics (ticket 38): explicit consent per WABA (Meta's
//! `is_enabled_for_insights=true` is permanent), daily per-Template volume
//! from `template_analytics`, and webhook volume when statuses carry a
//! Template id.

use shared_entities::cost_impact::{VolumeSource, utc_date};

/// A system user token used for template analytics calls. No `Debug`, no
/// `Display`: it must never be logged.
#[derive(Clone)]
pub struct MetaToken(String);

impl MetaToken {
    pub fn parse(raw: impl Into<String>) -> Option<Self> {
        let raw = raw.into();
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| Self(trimmed.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// One connected WABA that may opt in and be polled.
pub struct AnalyticsTarget {
    pub workspace_id: String,
    pub connection_id: String,
    pub waba_id: String,
    /// Meta's currency of the WABA, if known.
    pub currency: Option<String>,
    pub token: MetaToken,
}

/// Stored consent of one Workspace for one WABA. Meta's opt-in cannot be
/// turned off once enabled, so this row is kept forever.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnalyticsConsent {
    pub workspace_id: String,
    pub waba_id: String,
    pub connection_id: String,
    pub consented_by_id: String,
    pub consented_by_email: String,
    pub consented_at: i64,
}

/// One day of Template volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeDay {
    pub waba_id: String,
    pub template_id: String,
    /// `YYYY-MM-DD` (UTC).
    pub date: String,
    pub sent: i64,
    pub delivered: i64,
}

/// Volume summary over the trailing period, or unknown.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TemplateVolume {
    pub period_days: u32,
    pub volume: i64,
    pub source: VolumeSource,
}

/// One `template_analytics` data point as Meta returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsPoint {
    pub template_id: String,
    /// Unix seconds of the day start (UTC).
    pub start: i64,
    pub sent: i64,
    pub delivered: i64,
}

/// Day (UTC `YYYY-MM-DD`) of a Meta daily start timestamp.
pub fn day_of(start: i64) -> String {
    utc_date(start)
}

/// Aggregates Meta points into per-Template, per-day rows inside `[start,
/// end)`; points outside the window or with a foreign Template id are
/// ignored. Sorted by (template id, date) for deterministic writes/tests.
pub fn aggregate_points(
    waba_id: &str,
    template_ids: &[String],
    window: (i64, i64),
    points: &[AnalyticsPoint],
) -> Vec<VolumeDay> {
    use std::collections::BTreeMap;
    let mut days: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
    for p in points {
        if p.start < window.0 || p.start >= window.1 {
            continue;
        }
        if !template_ids.iter().any(|id| id == &p.template_id) {
            continue;
        }
        let entry = days
            .entry((p.template_id.clone(), day_of(p.start)))
            .or_insert((0, 0));
        entry.0 += p.sent.max(0);
        entry.1 += p.delivered.max(0);
    }
    days.into_iter()
        .map(|((template_id, date), (sent, delivered))| VolumeDay {
            waba_id: waba_id.to_owned(),
            template_id,
            date,
            sent,
            delivered,
        })
        .collect()
}
