//! Coverage Watermark per (WABA, data kind): up to when we already hold
//! that data, from which source, and when Meta last pushed it to us. The
//! pollers use it to skip what a webhook already delivers (spec, ADR-0005):
//!
//! - The daily Safety Poll ([`PollRun::Safety`]) always runs.
//! - A routine poll ([`PollRun::Routine`], e.g. the 6-hourly month-end
//!   Template poll) is skipped only when the WABA is covered: a push Data
//!   Mode (Webhook, Tech Provider), Meta already pushed this kind of data
//!   for the WABA once (so the webhook field is subscribed), the push path
//!   is healthy, and the watermark is at most [`COVERAGE_MAX_AGE_SECS`]
//!   old (a Safety Poll or a push within about a day). Anything unknown
//!   polls: skipping is the exception.
//!
//! Each writer keeps its own mark ([`CoverageMarks`]: push, poll), so a
//! webhook and a poll never overwrite each other; the watermark is their
//! merge.

use shared_entities::observation::Observation;

use crate::domain::entities::connection::DataMode;
use crate::domain::entities::connection_health::{
    HealthState, SubscriptionStatus, WabaHealth, assess,
};

/// One daily Safety Poll interval plus slack: an older watermark means the
/// last Safety Poll failed and nothing was pushed since.
pub const COVERAGE_MAX_AGE_SECS: i64 = 26 * 3600;

/// A kind of data a Coverage Watermark is kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataKind {
    /// Template Category state (`template_category_update`, Template poll).
    TemplateCategory,
    /// Phone Number Quality Rating (`phone_number_quality_update`, quality
    /// poll; ticket 27).
    PhoneQuality,
    /// Spend's `pricing_analytics` poll watermark. Written on the Webhook ->
    /// Polling switch so the first spend poll does not re-price the day's
    /// webhook counters; the spend poller updates the same mark.
    PricingAnalytics,
}

impl DataKind {
    pub const ALL: &'static [DataKind] = &[
        DataKind::TemplateCategory,
        DataKind::PhoneQuality,
        DataKind::PricingAnalytics,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DataKind::TemplateCategory => "template_category",
            DataKind::PhoneQuality => "phone_quality",
            DataKind::PricingAnalytics => "pricing_analytics",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.as_str() == s)
    }

    /// The kind an Observation pushed by Meta delivers, if one is tracked.
    pub fn of(observation: &Observation) -> Option<(String, Self)> {
        match observation {
            Observation::TemplateCategoryUpdate(u) => {
                Some((u.template.waba_id.clone(), DataKind::TemplateCategory))
            }
            Observation::PhoneQualityUpdate(u) => Some((u.waba_id.clone(), DataKind::PhoneQuality)),
            _ => None,
        }
    }
}

/// The last push of one kind for one WABA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushMark {
    /// The push Data Mode that delivered it.
    pub source: DataMode,
    /// Meta's event time (Unix seconds).
    pub last_event_at: i64,
    /// When it arrived: the push path worked up to here.
    pub received_at: i64,
}

/// What each writer recorded for one (WABA, kind).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoverageMarks {
    pub push: Option<PushMark>,
    /// Last successful poll (Unix seconds).
    pub polled_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageWatermark {
    /// Who covered up to `covered_until` (`Polling` = a poll).
    pub source: DataMode,
    /// We hold this data up to here (Unix seconds).
    pub covered_until: i64,
    /// Meta's time of the last pushed event of this kind, if any ever came.
    pub last_event_at: Option<i64>,
}

impl CoverageMarks {
    /// The later of the two marks covers; the last push event is kept.
    pub fn watermark(&self) -> Option<CoverageWatermark> {
        let last_event_at = self.push.map(|p| p.last_event_at);
        let pushed = self.push.map(|p| (p.received_at, p.source));
        let polled = self.polled_at.map(|at| (at, DataMode::Polling));
        let (covered_until, source) = match (pushed, polled) {
            (Some(p), Some(q)) => {
                if p.0 > q.0 {
                    p
                } else {
                    q
                }
            }
            (Some(p), None) => p,
            (None, Some(q)) => q,
            (None, None) => return None,
        };
        Some(CoverageWatermark {
            source,
            covered_until,
            last_event_at,
        })
    }
}

/// Which scheduled poll this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollRun {
    /// Low-frequency poll that always runs, even with healthy webhooks.
    Safety,
    /// Extra poll that a healthy webhook makes unneeded.
    Routine,
}

/// The push path of the WABA works: a push Data Mode, events arrive with
/// no later error, and the last subscription attempt (if any) succeeded.
pub fn push_healthy(mode: DataMode, health: &WabaHealth, now: i64) -> bool {
    mode.receives_push()
        && assess(mode, health, now) == HealthState::Healthy
        && health
            .subscription
            .is_none_or(|(s, _)| s == SubscriptionStatus::Subscribed)
}

/// Should this run read the WABA from Meta?
pub fn poll_needed(
    run: PollRun,
    mode: DataMode,
    push_healthy: bool,
    watermark: Option<&CoverageWatermark>,
    now: i64,
) -> bool {
    if run == PollRun::Safety || !mode.receives_push() || !push_healthy {
        return true;
    }
    let Some(w) = watermark else {
        return true;
    };
    w.last_event_at.is_none() || now - w.covered_until > COVERAGE_MAX_AGE_SECS
}

/// (WABA, kind, latest event time) for every tracked kind Meta pushed in
/// these Observations, each pair once, in first-seen order.
pub fn pushed_kinds(observations: &[Observation]) -> Vec<(String, DataKind, i64)> {
    let mut out: Vec<(String, DataKind, i64)> = Vec::new();
    for o in observations {
        let Some((waba_id, kind)) = DataKind::of(o) else {
            continue;
        };
        let at = o.occurred_at();
        match out.iter_mut().find(|(w, k, _)| *w == waba_id && *k == kind) {
            Some(entry) => entry.2 = entry.2.max(at),
            None => out.push((waba_id, kind, at)),
        }
    }
    out
}
