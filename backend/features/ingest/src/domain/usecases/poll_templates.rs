//! Template polling (Polling Data Mode, ADR-0005): every connected WABA's
//! Templates are read from the Graph API and published as
//! `observation.template_state` Observations; `templates` owns the state,
//! the history and Reclassification detection.
//!
//! Schedules (spec): daily ([`POLL_TEMPLATES_JOB`]) and every 6h in the
//! last 5 days of the month ([`POLL_TEMPLATES_MONTH_END_JOB`], fired on
//! days 24-31 by EventBridge, which cannot say "last 5 days": runs outside
//! [`in_month_end_window`] do nothing).
//!
//! Same dedupe as webhooks (publish-then-mark by natural key): an unchanged
//! Template is published again only after the 7-day dedupe key expired, and
//! `templates` ignores a state it already holds. A WABA that fails (token
//! revoked, Meta throttling or down) is counted and skipped; the next run
//! retries. Workspaces with the `template_monitoring` flag off are skipped
//! (no Meta call). Each polled WABA records connection health (ticket 21):
//! a success is the last poll, a Meta error an issue.
//!
//! Coverage Watermark (ticket 24, `coverage_watermark`): the daily job is
//! the Safety Poll and always reads every WABA; the month-end job is a
//! routine poll and skips push-mode WABAs whose webhooks already cover
//! Template Categories. Every successful read advances the watermark.

use sha2::{Digest, Sha256};
use shared_entities::flag_catalog::TEMPLATE_MONITORING;
use shared_entities::observation::{Observation, TemplateRef, TemplateState};

use crate::domain::entities::connection::Template;
use crate::domain::entities::connection_health::{HealthIssue, HealthScope, IssueCode, Signal};
use crate::domain::entities::coverage_watermark::{DataKind, PollRun, poll_needed, push_healthy};
use crate::domain::entities::observation_scope::ObservationScope;
use crate::domain::repositories::{
    CoverageWatermarks, FeatureFlags, GraphError, HealthReader, HealthRecorder, MetaGraph,
    ObservationPublisher, ObservationRepository, PollTarget, PollTargets,
};
use crate::domain::usecases::manage_connections::note;
use crate::domain::usecases::record_observations::{RecordError, RecordReport};

/// Daily run: the Safety Poll (never skipped).
pub const POLL_TEMPLATES_JOB: &str = "poll-templates";
/// Every 6h on days 24-31; runs only in the last 5 days of the month.
pub const POLL_TEMPLATES_MONTH_END_JOB: &str = "poll-templates-month-end";

/// Days at the end of a month with the extra 6-hourly polls.
pub const MONTH_END_DAYS: u32 = 5;

const DAY: i64 = 86_400;

/// (year, month 1-12, day 1-31) of a Unix time, UTC (civil-from-days).
pub fn utc_date(unix: i64) -> (i64, u32, u32) {
    let z = unix.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// `now` falls in the last [`MONTH_END_DAYS`] days of its UTC month.
pub fn in_month_end_window(now: i64) -> bool {
    let (year, month, day) = utc_date(now);
    day + MONTH_END_DAYS > days_in_month(year, month)
}

/// Should this scheduled job poll now? `None`: not a Template poll job.
pub fn poll_due(job: &str, now: i64) -> Option<bool> {
    match job {
        POLL_TEMPLATES_JOB => Some(true),
        POLL_TEMPLATES_MONTH_END_JOB => Some(in_month_end_window(now)),
        _ => None,
    }
}

/// Safety Poll or routine poll. `None`: not a Template poll job.
pub fn poll_run(job: &str) -> Option<PollRun> {
    match job {
        POLL_TEMPLATES_JOB => Some(PollRun::Safety),
        POLL_TEMPLATES_MONTH_END_JOB => Some(PollRun::Routine),
        _ => None,
    }
}

/// The Observation of one Template read from Meta.
pub fn template_state(waba_id: &str, t: &Template, observed_at: i64) -> Observation {
    let content_sha256 = t
        .components
        .as_deref()
        .map(|c| {
            Sha256::digest(c.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        })
        .unwrap_or_default();
    Observation::TemplateState(TemplateState {
        template: TemplateRef {
            waba_id: waba_id.to_owned(),
            template_id: t.template_id.clone(),
            name: Some(t.name.clone()),
            language: t.language.clone(),
        },
        status: t.status.clone(),
        category: t.category.clone(),
        correct_category: t.correct_category.clone(),
        previous_category: t.previous_category.clone(),
        components: t.components.clone(),
        content_sha256,
        observed_at,
    })
}

/// Publishes the Templates of one WABA (publish-then-mark, like webhooks).
pub async fn record_templates(
    scope: &ObservationScope,
    waba_id: &str,
    templates: &[Template],
    observations: &dyn ObservationRepository,
    publisher: &dyn ObservationPublisher,
) -> Result<RecordReport, RecordError> {
    let mut report = RecordReport::default();
    for t in templates {
        let observation = template_state(waba_id, t, scope.received_at);
        if observations.is_published(scope, &observation).await? {
            report.duplicates += 1;
            continue;
        }
        publisher.publish(scope, &observation).await?;
        observations.mark_published(scope, &observation).await?;
        report.published += 1;
    }
    Ok(report)
}

pub struct PollPorts<'a> {
    pub targets: &'a dyn PollTargets,
    pub graph: &'a dyn MetaGraph,
    pub observations: &'a dyn ObservationRepository,
    pub publisher: &'a dyn ObservationPublisher,
    pub flags: &'a dyn FeatureFlags,
    pub health: &'a dyn HealthRecorder,
    pub health_reader: &'a dyn HealthReader,
    pub coverage: &'a dyn CoverageWatermarks,
}

/// The health issue a failed Graph call stands for.
pub fn issue_of(e: &GraphError) -> IssueCode {
    match e {
        GraphError::InvalidToken => IssueCode::TokenRejected,
        GraphError::NoAccess => IssueCode::WabaNotAccessible,
        GraphError::RateLimited { .. } => IssueCode::MetaRateLimited,
        GraphError::Unavailable(_) => IssueCode::MetaUnavailable,
        // Only the Embedded Signup code exchange answers this, never a poll.
        GraphError::InvalidCode => IssueCode::MetaUnavailable,
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PollReport {
    /// WABAs read from Meta.
    pub polled: usize,
    /// WABAs of Workspaces with the flag off.
    pub skipped: usize,
    /// Push-mode WABAs a routine poll skipped (covered by webhooks).
    pub covered: usize,
    /// WABAs Meta did not answer for (retried next run).
    pub failed: usize,
    pub published: usize,
    pub duplicates: usize,
}

/// Is the WABA covered for a routine poll of `kind`? Read errors count as
/// not covered (poll).
pub async fn covered(
    health_reader: &dyn HealthReader,
    coverage: &dyn CoverageWatermarks,
    target: &PollTarget,
    kind: DataKind,
    now: i64,
) -> bool {
    let health = match health_reader
        .waba_health(&target.connection_id, &target.waba_id)
        .await
    {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!(waba_id = %target.waba_id, error = %e, "health read failed, polling");
            return false;
        }
    };
    let marks = match coverage.marks(&target.waba_id, kind).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(waba_id = %target.waba_id, error = %e, "watermark read failed, polling");
            return false;
        }
    };
    let healthy = push_healthy(target.data_mode, &health, now);
    !poll_needed(
        PollRun::Routine,
        target.data_mode,
        healthy,
        marks.watermark().as_ref(),
        now,
    )
}

/// One run over every connected WABA. `Err` only for storage or bus
/// failures (the run is retried; already published states are deduped).
pub async fn poll_templates(
    ports: &PollPorts<'_>,
    run: PollRun,
    now: i64,
) -> Result<PollReport, RecordError> {
    let mut report = PollReport::default();
    let mut cursor = None;
    loop {
        let (targets, next) = ports.targets.page(cursor).await?;
        for target in targets {
            if !ports
                .flags
                .enabled(TEMPLATE_MONITORING, &target.workspace_id)
                .await
            {
                report.skipped += 1;
                continue;
            }
            if run == PollRun::Routine
                && target.data_mode.receives_push()
                && covered(
                    ports.health_reader,
                    ports.coverage,
                    &target,
                    DataKind::TemplateCategory,
                    now,
                )
                .await
            {
                report.covered += 1;
                continue;
            }
            let scope = HealthScope::Waba(target.waba_id.clone());
            let templates = match ports.graph.templates(&target.token, &target.waba_id).await {
                Ok(t) => t,
                Err(e) => {
                    tracing::warn!(waba_id = %target.waba_id, error = %e, "Template poll failed");
                    report.failed += 1;
                    let issue = HealthIssue {
                        code: issue_of(&e),
                        at: now,
                    };
                    note(
                        ports.health,
                        &target.connection_id,
                        scope,
                        Signal::Issue(issue),
                    )
                    .await;
                    continue;
                }
            };
            note(
                ports.health,
                &target.connection_id,
                scope,
                Signal::Poll { at: now },
            )
            .await;
            let scope = ObservationScope {
                workspace_id: target.workspace_id.clone(),
                connection_id: target.connection_id.clone(),
                received_at: now,
            };
            let r = record_templates(
                &scope,
                &target.waba_id,
                &templates,
                ports.observations,
                ports.publisher,
            )
            .await?;
            // After the publish: a watermark never claims unpublished data.
            if let Err(e) = ports
                .coverage
                .polled(&target.waba_id, DataKind::TemplateCategory, now)
                .await
            {
                tracing::warn!(waba_id = %target.waba_id, error = %e, "watermark not advanced");
            }
            report.polled += 1;
            report.published += r.published;
            report.duplicates += r.duplicates;
        }
        match next {
            Some(c) => cursor = Some(c),
            None => return Ok(report),
        }
    }
}
