//! Phone Number Quality Rating monitoring (ticket 27, spec: hourly, plus
//! real-time webhooks in push Data Modes).
//!
//! - Schedule `poll-quality` (hourly): every connected WABA's Phone Numbers
//!   are read from the Graph API (`quality_rating`). The run at
//!   [`SAFETY_HOUR_UTC`] is the daily Safety Poll (never skipped); the
//!   other runs are routine and skip push-mode WABAs whose quality
//!   webhooks already cover them (Coverage Watermark, kind
//!   `phone_quality`, same rule as Templates).
//! - Push: `phone_number_quality_update` is published as an Observation by
//!   the webhook path (deduped by natural key). Meta's payload has no
//!   rating (only `event` like `FLAGGED` / `UNFLAGGED` / `DOWNGRADE` and
//!   messaging limits) and names the number by its display number, so
//!   `ingest` consumes its own Observation and reads the WABA's Phone
//!   Numbers right away ([`refresh_after_push`]).
//! - Every reading goes through [`observe_quality`]: diff against the
//!   stored state (`phone_quality::assess`); a downgrade or recovery is
//!   published as `phone_quality.changed` (event id per revision) BEFORE
//!   the state is saved (a crash means the retry publishes the same id
//!   again; `alerts` drops it). The save is conditional on the version
//!   read: when a poll and a push refresh race, the first writer wins and
//!   the other re-reads and finds nothing new.
//! - Flag `quality_monitoring` off for the Workspace: no Meta call.

use shared_entities::flag_catalog::QUALITY_MONITORING;
use shared_entities::phone_quality::PhoneQualityChanged;

use crate::domain::entities::connection::PhoneNumber;
use crate::domain::entities::connection_health::{HealthIssue, HealthScope, Signal};
use crate::domain::entities::coverage_watermark::{DataKind, PollRun};
use crate::domain::entities::phone_quality::assess;
use crate::domain::repositories::{
    CoverageWatermarks, FeatureFlags, HealthReader, HealthRecorder, MetaGraph, PhoneQualityStore,
    PollTarget, PollTargets, QualitySignals, RepositoryError,
};
use crate::domain::usecases::manage_connections::note;
use crate::domain::usecases::poll_templates::{covered, issue_of};
use crate::domain::usecases::record_observations::RecordError;

/// Hourly run; the one at [`SAFETY_HOUR_UTC`] is the Safety Poll.
pub const POLL_QUALITY_JOB: &str = "poll-quality";
/// UTC hour of the daily quality Safety Poll.
pub const SAFETY_HOUR_UTC: i64 = 4;
/// Saves retried when another writer won the race.
const SAVE_TRIES: usize = 3;

/// Safety Poll once a day, routine otherwise.
pub fn quality_run(now: i64) -> PollRun {
    if now.rem_euclid(86_400) / 3600 == SAFETY_HOUR_UTC {
        PollRun::Safety
    } else {
        PollRun::Routine
    }
}

pub struct QualityPorts<'a> {
    pub targets: &'a dyn PollTargets,
    pub graph: &'a dyn MetaGraph,
    pub store: &'a dyn PhoneQualityStore,
    pub signals: &'a dyn QualitySignals,
    pub flags: &'a dyn FeatureFlags,
    pub health: &'a dyn HealthRecorder,
    pub health_reader: &'a dyn HealthReader,
    pub coverage: &'a dyn CoverageWatermarks,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct QualityReport {
    /// WABAs read from Meta.
    pub polled: usize,
    /// WABAs of Workspaces with the flag off.
    pub skipped: usize,
    /// Push-mode WABAs a routine run skipped (covered by webhooks).
    pub covered: usize,
    /// WABAs Meta did not answer for (retried next run).
    pub failed: usize,
    /// Downgrade / recovery signals published.
    pub signals: usize,
}

/// One reading of one Phone Number: diff, publish the change, save.
/// Returns whether a signal was published.
pub async fn observe_quality(
    ports: &QualityPorts<'_>,
    target: &PollTarget,
    phone: &PhoneNumber,
    now: i64,
) -> Result<bool, RecordError> {
    for _ in 0..SAVE_TRIES {
        let stored = ports
            .store
            .load(&target.waba_id, &phone.phone_number_id)
            .await?;
        let assessment = assess(&stored.state, phone.quality_rating.as_deref());
        let mut published = false;
        if let Some(a) = &assessment
            && let Some(change) = a.change
        {
            let signal = PhoneQualityChanged {
                workspace_id: target.workspace_id.clone(),
                waba_id: target.waba_id.clone(),
                phone_number_id: phone.phone_number_id.clone(),
                display_phone_number: phone.display_phone_number.clone(),
                verified_name: phone.verified_name.clone(),
                kind: change.kind,
                from_rating: change.from,
                to_rating: change.to,
                detected_at: now,
                revision: a.next.revision,
                first_seen: change.first_seen,
            };
            ports.signals.publish(&signal).await?;
            published = true;
        }
        let next = assessment.as_ref().map(|a| &a.next);
        if ports
            .store
            .save(&target.waba_id, phone, next, now, &stored)
            .await?
        {
            return Ok(published);
        }
        // Another writer saved first: re-read (it may hold the same reading).
    }
    Err(RecordError::Repository(RepositoryError(
        "phone quality save kept conflicting".to_owned(),
    )))
}

/// Reads one WABA's Phone Numbers and observes each. `Ok(None)`: Meta did
/// not answer (recorded as a health issue).
async fn read_waba(
    ports: &QualityPorts<'_>,
    target: &PollTarget,
    now: i64,
) -> Result<Option<usize>, RecordError> {
    let scope = HealthScope::Waba(target.waba_id.clone());
    let phones = match ports
        .graph
        .phone_numbers(&target.token, &target.waba_id)
        .await
    {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(waba_id = %target.waba_id, error = %e, "quality poll failed");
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
            return Ok(None);
        }
    };
    note(
        ports.health,
        &target.connection_id,
        scope,
        Signal::Poll { at: now },
    )
    .await;
    let mut signals = 0;
    for phone in &phones {
        if observe_quality(ports, target, phone, now).await? {
            signals += 1;
        }
    }
    // After the publishes: a watermark never claims unpublished data.
    if let Err(e) = ports
        .coverage
        .polled(&target.waba_id, DataKind::PhoneQuality, now)
        .await
    {
        tracing::warn!(waba_id = %target.waba_id, error = %e, "watermark not advanced");
    }
    Ok(Some(signals))
}

/// One scheduled run over every connected WABA. `Err` only for storage or
/// bus failures (the run is retried; nothing is published twice under a
/// new id).
pub async fn poll_quality(
    ports: &QualityPorts<'_>,
    run: PollRun,
    now: i64,
) -> Result<QualityReport, RecordError> {
    let mut report = QualityReport::default();
    let mut cursor = None;
    loop {
        let (targets, next) = ports.targets.page(cursor).await?;
        for target in targets {
            if !ports
                .flags
                .enabled(QUALITY_MONITORING, &target.workspace_id)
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
                    DataKind::PhoneQuality,
                    now,
                )
                .await
            {
                report.covered += 1;
                continue;
            }
            match read_waba(ports, &target, now).await? {
                Some(signals) => {
                    report.polled += 1;
                    report.signals += signals;
                }
                None => report.failed += 1,
            }
        }
        match next {
            Some(c) => cursor = Some(c),
            None => return Ok(report),
        }
    }
}

/// Meta pushed a quality event for the WABA: read its Phone Numbers now.
/// `Ok(false)`: nothing read (unknown WABA, flag off, or Meta did not
/// answer: the next poll catches up).
pub async fn refresh_after_push(
    ports: &QualityPorts<'_>,
    connection_id: &str,
    waba_id: &str,
    now: i64,
) -> Result<bool, RecordError> {
    let Some(target) = ports.targets.find(connection_id, waba_id).await? else {
        return Ok(false);
    };
    if !ports
        .flags
        .enabled(QUALITY_MONITORING, &target.workspace_id)
        .await
    {
        return Ok(false);
    }
    Ok(read_waba(ports, &target, now).await?.is_some())
}
