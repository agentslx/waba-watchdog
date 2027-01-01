//! Per-template analytics (ticket 38): consent-gated Meta opt-in, daily
//! `template_analytics` polling in batches of at most 10 Template ids,
//! watermark-aware, and cost impact (Template volume × price gap).
//!
//! - Nothing calls Meta before the Workspace explicitly consented for the
//!   WABA: Meta's opt-in is permanent (`is_enabled_for_insights=true`).
//! - Polling reads completed UTC days since the WABA's watermark (first
//!   run: the last [`INITIAL_LOOKBACK_DAYS`] days) and stores per-Template
//!   daily volume. A failed batch leaves the watermark unchanged.
//! - Volume for cost impact comes from `template_analytics` when present,
//!   else from delivered message statuses that carried a Template id;
//!   otherwise it is unknown (`None`), never guessed.

use std::collections::BTreeMap;

use shared_entities::cost_impact::{
    CostImpact, VolumeSource, cost_impact, period_end, period_start,
};
use shared_entities::flag_catalog::TEMPLATE_MONITORING;

use crate::domain::entities::analytics::{
    AnalyticsConsent, AnalyticsPoint, AnalyticsTarget, MetaToken, TemplateVolume, VolumeDay,
    aggregate_points,
};
use crate::domain::repositories::{
    AnalyticsConsentRepository, AnalyticsGraphError, CostImpactData, FeatureFlags, StoreError,
    TemplateAnalyticsGraph, TemplateAnalyticsStore, TemplateAnalyticsTargets, WorkspaceLookup,
};

/// Cost impact outcome: known, or which fact was missing (never guessed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CostImpactOutcome {
    Known(CostImpact),
    /// No Template volume: no analytics (no opt-in yet) and no delivered
    /// message statuses with the Template id.
    VolumeUnknown,
    /// Volume known, but no Rate Card price gap for the Categories.
    GapUnknown,
}

impl CostImpactOutcome {
    /// The impact when it is known, else `None`.
    pub fn impact(self) -> Option<CostImpact> {
        match self {
            Self::Known(i) => Some(i),
            _ => None,
        }
    }
}

/// Scheduled job name (`{"schedule": "poll-template-analytics"}`, daily).
pub const POLL_TEMPLATE_ANALYTICS_JOB: &str = "poll-template-analytics";
/// Meta allows at most 10 Template ids per `template_analytics` call.
pub const MAX_BATCH: usize = 10;
/// First run without a watermark reads this much history.
pub const INITIAL_LOOKBACK_DAYS: i64 = 30;
const DAY: i64 = 86_400;

/// Start of the UTC day of `now`.
pub fn day_start(now: i64) -> i64 {
    now.div_euclid(DAY) * DAY
}

// ---- consent ---------------------------------------------------------------

pub struct ConsentPorts<'a> {
    pub targets: &'a dyn TemplateAnalyticsTargets,
    pub graph: &'a dyn TemplateAnalyticsGraph,
    pub consents: &'a dyn AnalyticsConsentRepository,
}

#[derive(Debug, thiserror::Error)]
pub enum ConsentError {
    #[error("member may not change Workspace settings")]
    Forbidden,
    #[error("WABA not found in this Workspace")]
    NotFound,
    #[error(transparent)]
    Graph(AnalyticsGraphError),
    #[error(transparent)]
    Store(StoreError),
}

impl From<StoreError> for ConsentError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// Records explicit consent for a WABA and enables Meta's permanent
/// per-template analytics opt-in. Idempotent once consented.
#[allow(clippy::too_many_arguments)]
pub async fn give_consent(
    ports: &ConsentPorts<'_>,
    workspace_id: &str,
    can_manage: bool,
    actor_id: &str,
    actor_email: &str,
    connection_id: &str,
    waba_id: &str,
    now: i64,
) -> Result<AnalyticsConsent, ConsentError> {
    if !can_manage {
        return Err(ConsentError::Forbidden);
    }
    if let Some(existing) = ports.consents.get(workspace_id, waba_id).await? {
        return Ok(existing);
    }
    let Some(target) = ports
        .targets
        .find(workspace_id, connection_id, waba_id)
        .await?
    else {
        return Err(ConsentError::NotFound);
    };
    ports
        .graph
        .enable_insights(&target.token, waba_id)
        .await
        .map_err(ConsentError::Graph)?;
    let consent = AnalyticsConsent {
        workspace_id: workspace_id.to_owned(),
        waba_id: waba_id.to_owned(),
        connection_id: connection_id.to_owned(),
        consented_by_id: actor_id.to_owned(),
        consented_by_email: actor_email.to_owned(),
        consented_at: now,
    };
    match ports.consents.save(&consent).await {
        Ok(()) => Ok(consent),
        Err(StoreError::Conflict) => ports
            .consents
            .get(workspace_id, waba_id)
            .await?
            .ok_or(StoreError::Conflict.into()),
        Err(e) => {
            // Meta is permanently opted-in now, but this Workspace has no
            // local consent record: visible for ops to repair by hand.
            tracing::warn!(
                workspace_id,
                waba_id,
                error = %e,
                "Meta insights enabled but the consent could not be stored"
            );
            Err(e.into())
        }
    }
}

// ---- polling ---------------------------------------------------------------

pub struct PollPorts<'a> {
    pub targets: &'a dyn TemplateAnalyticsTargets,
    pub graph: &'a dyn TemplateAnalyticsGraph,
    pub consents: &'a dyn AnalyticsConsentRepository,
    pub store: &'a dyn TemplateAnalyticsStore,
    pub flags: &'a dyn FeatureFlags,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AnalyticsPollReport {
    /// WABAs read from Meta.
    pub polled: usize,
    /// WABAs skipped (flag off, or no consent).
    pub skipped: usize,
    /// WABAs whose watermark already covered the window (or no Templates).
    pub covered: usize,
    /// WABAs Meta did not answer for (watermark unchanged; retried).
    pub failed: usize,
    /// `template_analytics` calls made (each with at most [`MAX_BATCH`] ids).
    pub calls: usize,
}

/// One scheduled run over every connected WABA. A WABA is polled only
/// when the Workspace consented for it; batches never exceed
/// [`MAX_BATCH`] Template ids.
pub async fn poll_template_analytics(
    ports: &PollPorts<'_>,
    now: i64,
) -> Result<AnalyticsPollReport, StoreError> {
    let end = day_start(now);
    let mut report = AnalyticsPollReport::default();
    let mut cursor = None;
    loop {
        let (targets, next) = ports.targets.page(cursor).await?;
        for target in targets {
            match poll_target(ports, &target, end, &mut report).await? {
                TargetOutcome::Polled => report.polled += 1,
                TargetOutcome::Skipped => report.skipped += 1,
                TargetOutcome::Covered => report.covered += 1,
                TargetOutcome::Failed => report.failed += 1,
            }
        }
        match next {
            Some(c) => cursor = Some(c),
            None => return Ok(report),
        }
    }
}

enum TargetOutcome {
    Polled,
    Skipped,
    Covered,
    Failed,
}

async fn poll_target(
    ports: &PollPorts<'_>,
    target: &AnalyticsTarget,
    end: i64,
    report: &mut AnalyticsPollReport,
) -> Result<TargetOutcome, StoreError> {
    if !ports
        .flags
        .enabled(TEMPLATE_MONITORING, &target.workspace_id)
        .await
    {
        return Ok(TargetOutcome::Skipped);
    }
    // Consent gates every Meta call.
    if ports
        .consents
        .get(&target.workspace_id, &target.waba_id)
        .await?
        .is_none()
    {
        return Ok(TargetOutcome::Skipped);
    }
    let mut ids = ports
        .store
        .templates_of_waba(&target.workspace_id, &target.waba_id)
        .await?;
    if ids.is_empty() {
        return Ok(TargetOutcome::Covered);
    }
    ids.sort();
    ids.dedup();
    let watermark = ports.store.watermark(&target.waba_id).await?;
    if watermark.is_some_and(|w| w >= end) {
        return Ok(TargetOutcome::Covered);
    }
    let start = watermark.unwrap_or(end - INITIAL_LOOKBACK_DAYS * DAY);
    if start >= end {
        return Ok(TargetOutcome::Covered);
    }
    for batch in ids.chunks(MAX_BATCH) {
        report.calls += 1;
        let points = match ports
            .graph
            .template_analytics(&target.token, &target.waba_id, batch, start, end)
            .await
        {
            Ok(points) => points,
            Err(e) => {
                tracing::warn!(
                    waba_id = %target.waba_id,
                    error = %e,
                    "template_analytics poll failed"
                );
                // No watermark advance: the window is retried next run.
                return Ok(TargetOutcome::Failed);
            }
        };
        let rows = aggregate_points(&target.waba_id, batch, (start, end), &points);
        ports
            .store
            .save_analytics_volumes(&target.workspace_id, &rows)
            .await?;
    }
    // After all batches succeeded.
    ports.store.set_watermark(&target.waba_id, end).await?;
    Ok(TargetOutcome::Polled)
}

// ---- volume and cost impact -----------------------------------------------

pub struct CostPorts<'a> {
    pub store: &'a dyn TemplateAnalyticsStore,
    pub data: &'a dyn CostImpactData,
    pub targets: &'a dyn TemplateAnalyticsTargets,
    pub workspaces: &'a dyn WorkspaceLookup,
}

fn sum_in_range(rows: &[VolumeDay], from_date: &str, to_date: &str) -> (i64, usize) {
    let mut total = 0i64;
    let mut count = 0usize;
    for row in rows {
        if row.date.as_str() >= from_date && row.date.as_str() <= to_date {
            total += row.delivered.max(0);
            count += 1;
        }
    }
    (total, count)
}

/// Volume of the trailing period ending at `at`: analytics when present,
/// else webhook statuses, else unknown (`None`).
pub async fn template_volume(
    ports: &CostPorts<'_>,
    workspace_id: &str,
    template_id: &str,
    at: i64,
) -> Result<Option<TemplateVolume>, StoreError> {
    let from_date = period_start(at);
    let to_date = period_end(at);
    let analytics = ports
        .store
        .analytics_volumes(workspace_id, template_id, &from_date, &to_date)
        .await?;
    let (volume, days) = sum_in_range(&analytics, &from_date, &to_date);
    if days > 0 {
        return Ok(Some(TemplateVolume {
            // The days actually summed: partial coverage is shown honestly,
            // never the full window.
            period_days: days as u32,
            volume,
            source: VolumeSource::Analytics,
        }));
    }
    let webhook = ports
        .store
        .webhook_volumes(workspace_id, template_id, &from_date, &to_date)
        .await?;
    let (volume, days) = sum_in_range(&webhook, &from_date, &to_date);
    if days > 0 {
        return Ok(Some(TemplateVolume {
            period_days: days as u32,
            volume,
            source: VolumeSource::Webhook,
        }));
    }
    Ok(None)
}

/// Cost impact of a Reclassification at `at`, and which fact was missing
/// when it is unknown. The WABA's Meta billing currency picks the Rate
/// Card currency when the card has several (a card without it stays
/// unknown, never a guessed currency).
#[allow(clippy::too_many_arguments)]
pub async fn cost_impact_of(
    ports: &CostPorts<'_>,
    workspace_id: &str,
    waba_id: &str,
    template_id: &str,
    from_category: Option<&str>,
    to_category: &str,
    at: i64,
) -> Result<CostImpactOutcome, StoreError> {
    let Some(volume) = template_volume(ports, workspace_id, template_id, at).await? else {
        return Ok(CostImpactOutcome::VolumeUnknown);
    };
    let cards = ports.data.rate_cards().await?;
    let day = period_end(at);
    let fx = ports.data.fx_at_or_before(&day).await?;
    let workspace_currency = ports.workspaces.workspace_currency(workspace_id).await?;
    let preferred = ports.targets.waba_currency(workspace_id, waba_id).await?;
    Ok(
        match cost_impact(
            volume.volume,
            volume.source,
            volume.period_days,
            from_category,
            to_category,
            &cards,
            at,
            preferred.as_deref(),
            workspace_currency.as_deref(),
            fx.as_ref(),
        ) {
            Some(impact) => CostImpactOutcome::Known(impact),
            None => CostImpactOutcome::GapUnknown,
        },
    )
}

/// Test helper: sum points by (template, day) (re-exported for tests).
pub fn group_points(points: &[AnalyticsPoint]) -> BTreeMap<(String, String), (i64, i64)> {
    let mut out = BTreeMap::new();
    for p in points {
        let e = out
            .entry((
                p.template_id.clone(),
                crate::domain::entities::analytics::day_of(p.start),
            ))
            .or_insert((0, 0));
        e.0 += p.sent;
        e.1 += p.delivered;
    }
    out
}

/// A fresh token for tests and callers that already hold a raw string.
pub fn token(raw: impl Into<String>) -> Option<MetaToken> {
    MetaToken::parse(raw)
}
