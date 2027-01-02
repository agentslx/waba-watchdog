//! `pricing_analytics` polling (ticket 31, spec "Data acquisition" and
//! "Money"):
//!
//! - Polling-only WABAs: every 30 min (`HALF_HOUR` buckets), watermark
//!   aware (covered windows are skipped). Meta's volume is stored as
//!   Meta-Reported Spend AND priced with the Rate Card into Estimated Spend
//!   counters (volume x Rate Card; unknown country/category -> unpriced).
//! - Push-mode WABAs (Webhook / Tech Provider): daily reconcile only. They
//!   get Meta-Reported Spend but no poller counter writes; their Estimated
//!   Spend comes from webhook statuses.
//!
//! Meta may hide `cost` (Solution Partner credit line): volume is still
//! stored and cost is left absent (`cost_returned = false`). A failed Meta
//! call never advances the watermark, so the next run retries the window.

use std::collections::{BTreeMap, VecDeque};

use crate::domain::entities::meta_spend::{
    PRICING_ANALYTICS_KIND, PRICING_ANALYTICS_RECONCILE_KIND, SourceMode,
};
use crate::domain::entities::rate_card::{Category, RateCardBook};
use crate::domain::repositories::{
    AnalyticsPoint, DayAdd, Dimension, MetaBreakdownAdd, MetaDayAdd, PricingAnalyticsGraph,
    PricingStore, PricingTargets, RepoError, WorkspaceInfo, WorkspaceSettingsInfo,
};
use crate::domain::usecases::bill_message::{local_date, normalize_pricing_value};
use crate::domain::usecases::budgets::{BudgetDeps, evaluate_after_spend};
use crate::domain::usecases::price_message::{
    MessageToPrice, Price, SERVICE_FREE_PER_MONTH, market_name, price_message,
};

/// Scheduled job name (`{"schedule": "poll-pricing-analytics"}`).
pub const POLL_PRICING_JOB: &str = "poll-pricing-analytics";
pub const HALF_HOUR_SECS: i64 = 1_800;
const DAY_SECS: i64 = 86_400;
/// First run without a watermark reads this much history (Meta's analytics
/// can lag; matching the Rate Card and Meta's half-hour buckets).
pub const INITIAL_LOOKBACK_SECS: i64 = 2 * DAY_SECS;
const DEFAULT_TIMEZONE: &str = "UTC";
const DEFAULT_CURRENCY: &str = "USD";
const UNKNOWN: &str = "unknown";
/// ADR-0002: one transaction writes at most 100 items (watermark + day rows
/// + counters). A chunk over this limit is split into smaller time windows.
pub const MAX_POLL_TRANSACTION_ITEMS: usize = 100;

/// The window `[start, end)` to request from Meta, or `None` when the
/// watermark already covers it. Polling WABAs use half-hour boundaries;
/// push-mode WABAs reconcile completed UTC days (daily).
pub fn poll_window(mode: SourceMode, now: i64, watermark: Option<i64>) -> Option<(i64, i64)> {
    if mode.polling_only() {
        let end = now - now.rem_euclid(HALF_HOUR_SECS);
        if watermark.is_some_and(|w| w >= end) {
            return None;
        }
        let start = watermark.unwrap_or(end - INITIAL_LOOKBACK_SECS);
        (start < end).then_some((start, end))
    } else {
        let end = now - now.rem_euclid(DAY_SECS);
        if watermark.is_some_and(|w| w >= end) {
            return None;
        }
        let start = watermark.unwrap_or(end - INITIAL_LOOKBACK_SECS);
        (start < end).then_some((start, end))
    }
}

pub struct PricingPorts<'a> {
    pub targets: &'a dyn PricingTargets,
    pub graph: &'a dyn PricingAnalyticsGraph,
    pub store: &'a dyn PricingStore,
    pub workspaces: &'a dyn WorkspaceInfo,
    pub book: &'a RateCardBook,
    /// Budget evaluation (ticket 32). `None` in focused pricing tests.
    pub budgets: Option<&'a BudgetDeps<'a>>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PollReport {
    /// WABAs read from Meta and applied (all chunks succeeded).
    pub polled: usize,
    /// WABAs skipped because the watermark already covered the window.
    pub covered: usize,
    /// WABAs that failed (Meta or storage; watermark not advanced past the
    /// failed chunk, retried next run).
    pub failed: usize,
}

fn normalized_free_value(s: Option<&str>) -> Option<String> {
    s.map(normalize_pricing_value)
}

struct PricedVolume {
    micros: i64,
    currency: String,
    market: String,
    category: String,
    free: i64,
    unpriced: i64,
}

fn price_volume(
    book: &RateCardBook,
    settings: &WorkspaceSettingsInfo,
    point: &AnalyticsPoint,
) -> PricedVolume {
    let category = point
        .pricing_category
        .as_deref()
        .and_then(Category::from_meta);
    let ptype = normalized_free_value(point.pricing_type.as_deref());
    let free_service =
        category == Some(Category::Service) && ptype.as_deref() == Some("free_customer_service");
    let free_entry = ptype.as_deref() == Some("free_entry_point");
    if free_service || free_entry {
        let market = market_name(book, point.start, point.country.as_deref())
            .unwrap_or_else(|| UNKNOWN.into());
        let category = category.map(Category::as_str).unwrap_or(UNKNOWN);
        return PricedVolume {
            micros: 0,
            currency: settings.currency.clone(),
            market,
            category: category.to_owned(),
            free: point.volume,
            unpriced: 0,
        };
    }
    let price = price_message(
        book,
        &MessageToPrice {
            at: point.start,
            recipient_country: point.country.as_deref(),
            category: point.pricing_category.as_deref(),
            // Polling has no Phone dimension, so the Service free tier cannot
            // be counted per Phone Number: estimate every paid Service message
            // at the Utility rate (documented limitation).
            service_sent_before: SERVICE_FREE_PER_MONTH,
        },
    );
    if let Price::Priced(p) = price {
        return PricedVolume {
            micros: p.amount.micros.saturating_mul(point.volume),
            currency: p.amount.currency,
            market: p.market,
            category: p.category.as_str().to_owned(),
            free: 0,
            unpriced: 0,
        };
    }
    PricedVolume {
        micros: 0,
        currency: settings.currency.clone(),
        market: UNKNOWN.to_owned(),
        category: category.map(Category::as_str).unwrap_or(UNKNOWN).to_owned(),
        free: 0,
        unpriced: point.volume,
    }
}

struct CounterDelta {
    micros: i64,
    messages: i64,
    free: i64,
    unpriced: i64,
}

fn add_counter(
    adds: &mut Vec<DayAdd>,
    date: &str,
    dimension: Dimension,
    value: &str,
    currency: &str,
    delta: &CounterDelta,
) {
    if let Some(existing) = adds.iter_mut().find(|a| {
        a.date == date && a.dimension == dimension && a.value == value && a.currency == currency
    }) {
        existing.micros += delta.micros;
        existing.messages += delta.messages;
        existing.free_messages += delta.free;
        existing.unpriced_messages += delta.unpriced;
        return;
    }
    adds.push(DayAdd {
        date: date.to_owned(),
        dimension,
        value: value.to_owned(),
        currency: currency.to_owned(),
        micros: delta.micros,
        messages: delta.messages,
        free_messages: delta.free,
        unpriced_messages: delta.unpriced,
    });
}

/// Aggregates Meta data points into Meta-Reported Spend day rows (all
/// modes) and, for Polling-only WABAs, Estimated Spend day counters.
/// Points outside `window` are ignored (guard in addition to Meta's own
/// window filter).
pub fn aggregate_points(
    book: &RateCardBook,
    waba_id: &str,
    mode: SourceMode,
    meta_currency: Option<&str>,
    settings: &WorkspaceSettingsInfo,
    window: (i64, i64),
    points: &[AnalyticsPoint],
) -> (Vec<MetaDayAdd>, Vec<DayAdd>) {
    let (start, end) = window;
    struct MetaBucket {
        volume: i64,
        cost_micros: i64,
        cost_returned: bool,
    }
    let store_cost = meta_currency.is_some();
    let currency = meta_currency.unwrap_or(&settings.currency).to_owned();
    let mut meta: BTreeMap<(String, String), MetaBucket> = BTreeMap::new();
    let mut breakdown: BTreeMap<(String, String, String, String), MetaBucket> = BTreeMap::new();
    let mut day_adds: Vec<DayAdd> = Vec::new();

    for point in points {
        if point.start < start || point.start >= end || point.volume <= 0 {
            continue;
        }
        let date = local_date(point.start, &settings.timezone)
            .or_else(|_| local_date(point.start, DEFAULT_TIMEZONE))
            .expect("UTC is a valid time zone");
        let meta_bucket = meta
            .entry((date.clone(), currency.clone()))
            .or_insert(MetaBucket {
                volume: 0,
                cost_micros: 0,
                cost_returned: false,
            });
        meta_bucket.volume += point.volume;
        // Without the WABA's Meta currency, cost would be mislabelled in the
        // Workspace currency: keep volume only (cost_not_returned).
        if store_cost && let Some(cost) = point.cost_micros {
            meta_bucket.cost_micros += cost;
            meta_bucket.cost_returned = true;
        }
        let meta_category = point
            .pricing_category
            .as_deref()
            .and_then(Category::from_meta)
            .map(Category::as_str)
            .unwrap_or(UNKNOWN);
        let meta_market = market_name(book, point.start, point.country.as_deref())
            .unwrap_or_else(|| UNKNOWN.into());
        let b = breakdown
            .entry((
                date.clone(),
                currency.clone(),
                meta_market,
                meta_category.to_owned(),
            ))
            .or_insert(MetaBucket {
                volume: 0,
                cost_micros: 0,
                cost_returned: false,
            });
        b.volume += point.volume;
        if store_cost && let Some(cost) = point.cost_micros {
            b.cost_micros += cost;
            b.cost_returned = true;
        }
        if !mode.polling_only() {
            continue;
        }
        let priced = price_volume(book, settings, point);
        let adds = [
            (Dimension::Total, ""),
            (Dimension::Waba, waba_id),
            (Dimension::Market, priced.market.as_str()),
            (Dimension::Category, priced.category.as_str()),
        ];
        let delta = CounterDelta {
            micros: priced.micros,
            messages: point.volume,
            free: priced.free,
            unpriced: priced.unpriced,
        };
        for (dimension, value) in adds {
            add_counter(
                &mut day_adds,
                &date,
                dimension,
                value,
                &priced.currency,
                &delta,
            );
        }
    }

    let meta_adds = meta
        .into_iter()
        .map(|((date, currency), bucket)| {
            let slices = breakdown
                .iter()
                .filter(|((d, c, _, _), _)| *d == date && *c == currency)
                .map(|((_, _, market, category), b)| MetaBreakdownAdd {
                    market: market.clone(),
                    category: category.clone(),
                    volume: b.volume,
                    cost_micros: b.cost_micros,
                    cost_returned: b.cost_returned,
                })
                .collect();
            MetaDayAdd {
                date,
                currency,
                volume: bucket.volume,
                cost_micros: bucket.cost_micros,
                cost_returned: bucket.cost_returned,
                breakdown: slices,
            }
        })
        .collect();
    (meta_adds, day_adds)
}

/// Splits `[start, end)` into UTC-day sub-windows so each chunk commits on
/// its own and a stale watermark advances durably day by day.
fn day_chunks(start: i64, end: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut at = start;
    while at < end {
        let next_midnight = at - at.rem_euclid(DAY_SECS) + DAY_SECS;
        let to = end.min(next_midnight);
        out.push((at, to));
        at = to;
    }
    out
}

/// Splits a chunk in half when its writes exceed the transaction cap.
fn split_chunk(start: i64, end: i64) -> Option<((i64, i64), (i64, i64))> {
    let len = end - start;
    if len <= HALF_HOUR_SECS {
        return None;
    }
    let mid = start + len / 2;
    Some(((start, mid), (mid, end)))
}

enum TargetOutcome {
    Polled,
    Covered,
    Failed,
}

async fn poll_target(
    ports: &PricingPorts<'_>,
    target: &crate::domain::repositories::PricingTarget,
    now: i64,
) -> TargetOutcome {
    let polling_only = target.mode.polling_only();
    let polled_watermark = match ports
        .store
        .covered_until(&target.waba_id, PRICING_ANALYTICS_KIND)
        .await
    {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!(waba_id = %target.waba_id, error = %e, "pricing_analytics watermark read failed");
            return TargetOutcome::Failed;
        }
    };
    let reconcile_watermark = if polling_only {
        None
    } else {
        match ports
            .store
            .covered_until(&target.waba_id, PRICING_ANALYTICS_RECONCILE_KIND)
            .await
        {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(waba_id = %target.waba_id, error = %e, "pricing_analytics reconcile watermark read failed");
                return TargetOutcome::Failed;
            }
        }
    };
    let watermark = match (polled_watermark, reconcile_watermark) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let watermark_kind = if polling_only {
        PRICING_ANALYTICS_KIND
    } else {
        PRICING_ANALYTICS_RECONCILE_KIND
    };
    let Some((start, end)) = poll_window(target.mode, now, watermark) else {
        return TargetOutcome::Covered;
    };
    let settings = match ports.workspaces.settings_of(&target.workspace_id).await {
        Ok(Some(settings)) => settings,
        Ok(None) => WorkspaceSettingsInfo {
            timezone: DEFAULT_TIMEZONE.to_owned(),
            currency: DEFAULT_CURRENCY.to_owned(),
        },
        Err(e) => {
            tracing::warn!(waba_id = %target.waba_id, error = %e, "workspace settings read failed");
            return TargetOutcome::Failed;
        }
    };
    let mut pending: VecDeque<(i64, i64)> = day_chunks(start, end).into();
    let mut applied_any = false;
    while let Some((chunk_start, chunk_end)) = pending.pop_front() {
        let points = match ports
            .graph
            .pricing_analytics(&target.token, &target.waba_id, chunk_start, chunk_end)
            .await
        {
            Ok(points) => points,
            Err(e) => {
                tracing::warn!(waba_id = %target.waba_id, error = %e, "pricing_analytics poll failed");
                return TargetOutcome::Failed;
            }
        };
        let (meta_days, day_adds) = aggregate_points(
            ports.book,
            &target.waba_id,
            target.mode,
            target.currency.as_deref(),
            &settings,
            (chunk_start, chunk_end),
            &points,
        );
        let writes = 1 + meta_days.len() + day_adds.len();
        if writes > MAX_POLL_TRANSACTION_ITEMS {
            if let Some((left, right)) = split_chunk(chunk_start, chunk_end) {
                pending.push_front(right);
                pending.push_front(left);
                continue;
            }
            tracing::warn!(
                waba_id = %target.waba_id,
                writes,
                "pricing_analytics chunk exceeds the transaction limit"
            );
            return TargetOutcome::Failed;
        }
        let applied = match ports
            .store
            .apply_poll(
                &target.workspace_id,
                &target.waba_id,
                watermark_kind,
                chunk_end,
                &meta_days,
                &day_adds,
            )
            .await
        {
            Ok(applied) => applied,
            Err(e) => {
                tracing::warn!(waba_id = %target.waba_id, error = %e, "pricing_analytics write failed");
                return TargetOutcome::Failed;
            }
        };
        if applied
            && let Some(budgets) = ports.budgets
            && let Err(e) =
                evaluate_after_spend(budgets, &target.workspace_id, &target.waba_id, now).await
        {
            tracing::warn!(
                waba_id = %target.waba_id,
                error = %e,
                "Budget evaluation after pricing poll failed"
            );
        }
        applied_any |= applied;
    }
    if applied_any {
        TargetOutcome::Polled
    } else {
        TargetOutcome::Covered
    }
}

/// One scheduled run over every connected WABA with a usable token.
/// Per-target failures (Meta or storage) are recorded and never stop the
/// rest of the run.
pub async fn poll_pricing(ports: &PricingPorts<'_>, now: i64) -> Result<PollReport, RepoError> {
    let mut report = PollReport::default();
    let mut cursor = None;
    loop {
        let (targets, next) = ports.targets.page(cursor).await?;
        for target in targets {
            match poll_target(ports, &target, now).await {
                TargetOutcome::Polled => report.polled += 1,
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
