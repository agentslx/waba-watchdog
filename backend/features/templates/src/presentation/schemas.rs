//! Wire types of the `templates` HTTP API.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::Limit;

use shared_entities::cost_impact::CostImpact;

use crate::domain::entities::analytics::{AnalyticsConsent, TemplateVolume};
use crate::domain::entities::lint::{
    Finding, LintLanguage, LintReport, LintRule, Part, RuleKind, Severity, Signal, Source,
    TemplateDraft, Verdict,
};
use crate::domain::entities::quota::LintUsage;
use crate::domain::entities::review::{LintReview, ReviewFailure, ReviewStatus};
use crate::domain::entities::template_state::{Revision, TemplateRecord};
use crate::domain::usecases::manage_rules::RuleInput;

// ---- user routes --------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftJson {
    #[serde(default)]
    pub header: Option<String>,
    pub body: String,
    #[serde(default)]
    pub footer: Option<String>,
    #[serde(default)]
    pub buttons: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LintRequest {
    /// App tag or Meta Template code (`es-419`, `pt_BR`, ...).
    pub language: String,
    pub draft: DraftJson,
    /// Variable name (`"1"`, `"order_id"`) -> sample value.
    #[serde(default)]
    pub samples: BTreeMap<String, String>,
    /// Also start an AI Lint review (async; counted against the monthly AI
    /// Lint Entitlement).
    #[serde(default)]
    pub ai: bool,
}

impl LintRequest {
    pub fn into_draft(self) -> TemplateDraft {
        let blank_to_none = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        TemplateDraft {
            header: blank_to_none(self.draft.header),
            body: self.draft.body,
            footer: blank_to_none(self.draft.footer),
            buttons: self
                .draft
                .buttons
                .into_iter()
                .filter(|b| !b.trim().is_empty())
                .collect(),
            samples: self.samples,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct UsageJson {
    /// `YYYY-MM` (UTC).
    pub period: String,
    pub used: u64,
    /// A number, `"unlimited"` or `"custom"`; `null` = Lint not in the Plan.
    pub limit: Option<Limit>,
    /// `null` when there is no fixed cap.
    pub remaining: Option<u64>,
}

impl From<&LintUsage> for UsageJson {
    fn from(u: &LintUsage) -> Self {
        UsageJson {
            period: u.period.clone(),
            used: u.used,
            limit: u.limit,
            remaining: u.remaining(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LintInfoResponse {
    /// Languages Lint has rules for (app tags).
    pub languages: Vec<&'static str>,
    pub usage: UsageJson,
    pub ai: AiInfoJson,
}

#[derive(Debug, Serialize)]
pub struct AiInfoJson {
    /// A model is configured and the `ai_lint` flag is on (else only the
    /// rules run).
    pub available: bool,
    /// AI Lints this month; `limit: null` = not in the Plan.
    pub usage: UsageJson,
}

/// The AI Lint part of a Lint response.
#[derive(Debug, Serialize)]
pub struct AiJson {
    /// `off` (not asked), `disabled` (feature flag `ai_lint` off, not
    /// counted), `unavailable` (no model), `not_in_plan`,
    /// `limit_reached`, `pending` (poll `GET /templates/lint/reviews/{id}`)
    /// or `failed` (could not be queued; not counted).
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    pub usage: UsageJson,
}

#[derive(Debug, Serialize)]
pub struct ReportJson {
    pub language: LintLanguage,
    pub verdict: Verdict,
    pub findings: Vec<FindingJson>,
}

/// `GET /templates/lint/reviews/{id}`.
#[derive(Debug, Serialize)]
pub struct ReviewResponse {
    pub id: String,
    /// `pending`, `running`, `done`, `failed`.
    pub state: ReviewStatus,
    /// `failed`: `timed_out`, `provider_error`, `invalid_output`.
    pub failure: Option<ReviewFailure>,
    /// `done`: rule and AI findings merged, verdict over both.
    pub report: Option<ReportJson>,
    /// AI Lints this month (a failed review is not counted).
    pub usage: UsageJson,
}

impl ReviewResponse {
    pub fn new(review: LintReview, usage: &LintUsage) -> Self {
        ReviewResponse {
            id: review.id,
            state: review.status,
            failure: review.failure,
            report: review.report.map(|r| ReportJson {
                language: r.language,
                verdict: r.verdict,
                findings: r.findings.into_iter().map(FindingJson::from).collect(),
            }),
            usage: UsageJson::from(usage),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LocationJson {
    pub part: Part,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variable: Option<String>,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Serialize)]
pub struct FindingJson {
    pub source: Source,
    pub rule_id: Option<String>,
    pub signal: Signal,
    pub severity: Severity,
    pub location: LocationJson,
    pub text: String,
    pub rewrite: String,
    pub note: Option<String>,
}

impl From<Finding> for FindingJson {
    fn from(f: Finding) -> Self {
        FindingJson {
            source: f.source,
            rule_id: f.rule_id,
            signal: f.signal,
            severity: f.severity,
            location: LocationJson {
                part: f.location.part,
                index: f.location.index,
                variable: f.location.variable,
                start: f.location.start,
                end: f.location.end,
            },
            text: f.text,
            rewrite: f.rewrite,
            note: f.note,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LintResponse {
    pub language: LintLanguage,
    pub verdict: Verdict,
    pub findings: Vec<FindingJson>,
    pub usage: UsageJson,
    pub ai: AiJson,
}

impl LintResponse {
    pub fn new(report: LintReport, usage: &LintUsage, ai: AiJson) -> Self {
        LintResponse {
            language: report.language,
            verdict: report.verdict,
            findings: report.findings.into_iter().map(FindingJson::from).collect(),
            usage: UsageJson::from(usage),
            ai,
        }
    }
}

/// Error body of a refused Lint: the code plus the usage to show.
#[derive(Debug, Serialize)]
pub struct RefusedJson {
    pub code: &'static str,
    pub usage: UsageJson,
}

// ---- admin routes -------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesQuery {
    pub language: String,
}

#[derive(Debug, Serialize)]
pub struct RulesResponse {
    pub language: LintLanguage,
    pub items: Vec<LintRule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleBody {
    pub kind: RuleKind,
    pub signal: Signal,
    pub severity: Severity,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(default)]
    pub threshold: u32,
    pub rewrite: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

fn enabled() -> bool {
    true
}

impl RuleBody {
    pub fn split(self) -> (RuleInput, Option<String>) {
        (
            RuleInput {
                kind: self.kind,
                signal: self.signal,
                severity: self.severity,
                enabled: self.enabled,
                terms: self.terms,
                threshold: self.threshold,
                rewrite: self.rewrite,
                note: self.note,
            },
            self.reason,
        )
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct DeleteQuery {
    #[serde(default)]
    pub reason: Option<String>,
}

// ---- Template monitoring (ticket 22) ------------------------------------------

/// Meta's appeal window after a Reclassification.
pub use crate::domain::entities::appeal_pack::APPEAL_WINDOW_SECS;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogQuery {
    pub flagged: Option<bool>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AppliedJson {
    pub from: Option<String>,
    pub to: String,
    pub at: i64,
    /// Last day to appeal with Meta (60 days).
    pub appeal_until: i64,
}

/// Ids are strings (Meta ids exceed 2^53).
#[derive(Debug, Serialize)]
pub struct TemplateSummaryJson {
    pub id: String,
    pub waba_id: String,
    pub name: String,
    pub language: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// `impending` | `applied` | null.
    pub flag: Option<&'static str>,
    pub impending_since: Option<i64>,
    pub applies_at: Option<i64>,
    pub applied: Option<AppliedJson>,
    pub revision: u32,
    pub first_seen_at: i64,
    /// Reading time of the current revision.
    pub changed_at: i64,
}

impl From<&TemplateRecord> for TemplateSummaryJson {
    fn from(r: &TemplateRecord) -> Self {
        TemplateSummaryJson {
            id: r.template_id.clone(),
            waba_id: r.waba_id.clone(),
            name: r.name.clone(),
            language: r.language.clone(),
            status: r.status.clone(),
            category: r.category.clone(),
            correct_category: r.correct_category.clone(),
            flag: r.flag().map(|f| f.as_str()),
            impending_since: r.impending_since,
            applies_at: r.applies_at,
            applied: r.applied.as_ref().map(|a| AppliedJson {
                from: a.from.clone(),
                to: a.to.clone(),
                at: a.at,
                appeal_until: a.at + APPEAL_WINDOW_SECS,
            }),
            revision: r.revision,
            first_seen_at: r.first_seen_at,
            changed_at: r.observed_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TemplateListJson {
    pub templates: Vec<TemplateSummaryJson>,
    /// Cursor of the next page; null = last page.
    pub next: Option<String>,
}

fn components(raw: Option<&str>) -> serde_json::Value {
    raw.and_then(|c| serde_json::from_str(c).ok())
        .unwrap_or(serde_json::Value::Null)
}

#[derive(Debug, Serialize)]
pub struct RevisionJson {
    pub revision: u32,
    pub observed_at: i64,
    pub changes: Vec<&'static str>,
    pub previous_category: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    /// Snapshot of Meta's `components` array (null when unknown).
    pub components: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct TemplateDetailJson {
    pub template: TemplateSummaryJson,
    /// Current content (Meta's `components`).
    pub components: serde_json::Value,
    /// Newest first.
    pub history: Vec<RevisionJson>,
    /// Delivered volume over the last 30 days, when known.
    pub volume: Option<TemplateVolumeJson>,
    /// Cost impact of the current Impending/Applied Reclassification, when
    /// volume and a Rate Card price gap are known; null = unknown.
    pub cost_impact: Option<CostImpact>,
}

#[derive(Debug, Serialize)]
pub struct TemplateVolumeJson {
    pub period_days: u32,
    pub volume: i64,
    /// `analytics` | `webhook`.
    pub source: &'static str,
}

impl From<&TemplateVolume> for TemplateVolumeJson {
    fn from(v: &TemplateVolume) -> Self {
        TemplateVolumeJson {
            period_days: v.period_days,
            volume: v.volume,
            source: v.source.as_str(),
        }
    }
}

impl TemplateDetailJson {
    pub fn new(
        record: &TemplateRecord,
        history: &[Revision],
        volume: Option<&TemplateVolume>,
        cost_impact: Option<CostImpact>,
    ) -> Self {
        TemplateDetailJson {
            template: TemplateSummaryJson::from(record),
            components: components(record.components.as_deref()),
            history: history.iter().map(revision_json).collect(),
            volume: volume.map(TemplateVolumeJson::from),
            cost_impact,
        }
    }
}

// ---- Per-template analytics consent (ticket 38) ------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentBody {
    pub connection_id: String,
    pub waba_id: String,
}

#[derive(Debug, Serialize)]
pub struct ConsentJson {
    pub waba_id: String,
    pub connection_id: String,
    pub consented_by_id: String,
    pub consented_by_email: String,
    pub consented_at: i64,
}

impl From<&AnalyticsConsent> for ConsentJson {
    fn from(c: &AnalyticsConsent) -> Self {
        ConsentJson {
            waba_id: c.waba_id.clone(),
            connection_id: c.connection_id.clone(),
            consented_by_id: c.consented_by_id.clone(),
            consented_by_email: c.consented_by_email.clone(),
            consented_at: c.consented_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ConsentListJson {
    pub consents: Vec<ConsentJson>,
}

#[derive(Debug, Serialize)]
pub struct ConsentOneJson {
    pub consent: ConsentJson,
}

pub fn revision_json(r: &Revision) -> RevisionJson {
    RevisionJson {
        revision: r.revision,
        observed_at: r.observed_at,
        changes: r.changes.iter().map(|c| c.as_str()).collect(),
        previous_category: r.previous_category.clone(),
        status: r.status.clone(),
        category: r.category.clone(),
        correct_category: r.correct_category.clone(),
        components: components(r.components.as_deref()),
    }
}
