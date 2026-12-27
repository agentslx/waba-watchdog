//! Wire types of the Appeal Pack routes (ticket 37).

use serde::{Deserialize, Serialize};

use crate::domain::entities::appeal_pack::{AppealDraft, AppealPack};
use crate::domain::entities::lint::{LintLanguage, Verdict};
use crate::domain::entities::quota::LintUsage;
use crate::domain::entities::review::{ReviewFailure, ReviewStatus};
use crate::presentation::schemas::{
    FindingJson, RevisionJson, TemplateSummaryJson, UsageJson, revision_json,
};

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PackQuery {
    /// The Reclassification's revision; none = the newest one.
    pub revision: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRequest {
    pub revision: u32,
}

#[derive(Debug, Serialize)]
pub struct PackReclassificationJson {
    pub revision: u32,
    pub from: Option<String>,
    pub to: String,
    /// When we detected it (Unix seconds).
    pub at: i64,
    /// Last moment to appeal (`at` + 60 days).
    pub deadline: i64,
    /// Whole days left, rounded up, at `generated_at`.
    pub days_left: i64,
    pub expired: bool,
}

#[derive(Debug, Serialize)]
pub struct CategoryStepJson {
    pub revision: u32,
    pub at: i64,
    pub category: Option<String>,
    pub correct_category: Option<String>,
    pub previous_category: Option<String>,
    pub changes: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct ObservationJson {
    pub observed_at: i64,
    pub category: Option<String>,
    pub correct_category: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EvidenceJson {
    /// `null` = there is a Lint result; else `no_content` |
    /// `language_unsupported`.
    pub unavailable: Option<&'static str>,
    pub language: Option<LintLanguage>,
    pub verdict: Option<Verdict>,
    pub findings: Vec<FindingJson>,
}

#[derive(Debug, Serialize)]
pub struct AiTextJson {
    /// `available` (a draft may start), `disabled` (flag
    /// `appeal_pack_ai_text` off), `unavailable` (no model), `not_in_plan`,
    /// `limit_reached`.
    pub state: &'static str,
    /// AI uses this month (AI Lints + AI appeal texts, `llm_lints_per_month`).
    pub usage: UsageJson,
}

#[derive(Debug, Serialize)]
pub struct DraftJson {
    pub id: String,
    /// `pending`, `running`, `done`, `failed`.
    pub state: ReviewStatus,
    pub failure: Option<ReviewFailure>,
    /// `done`: the drafted appeal text (English).
    pub text: Option<String>,
    pub created_at: i64,
}

impl From<AppealDraft> for DraftJson {
    fn from(d: AppealDraft) -> Self {
        DraftJson {
            id: d.id,
            state: d.status,
            failure: d.failure,
            text: d.text,
            created_at: d.created_at,
        }
    }
}

/// `GET /templates/catalog/{id}/appeal-pack`.
#[derive(Debug, Serialize)]
pub struct PackJson {
    pub template: TemplateSummaryJson,
    pub reclassification: PackReclassificationJson,
    /// Snapshot before the change (null: seen on the first reading).
    pub before: Option<RevisionJson>,
    pub after: RevisionJson,
    /// `true`: the content did not change with the Category; null: unknown.
    pub content_unchanged: Option<bool>,
    /// Oldest first.
    pub category_history: Vec<CategoryStepJson>,
    /// Every revision, oldest first.
    pub timeline: Vec<RevisionJson>,
    /// Category state Observations, oldest first.
    pub observations: Vec<ObservationJson>,
    pub evidence: EvidenceJson,
    /// English fill-in appeal text (`[...]` blanks).
    pub appeal_text: String,
    pub ai: AiTextJson,
    /// The AI appeal text of this Reclassification, if one was started.
    pub draft: Option<DraftJson>,
    pub generated_at: i64,
}

impl PackJson {
    pub fn new(pack: AppealPack, ai: AiTextJson, draft: Option<AppealDraft>, now: i64) -> Self {
        let r = &pack.reclassification;
        let evidence = match pack.evidence {
            Ok(e) => EvidenceJson {
                unavailable: None,
                language: Some(e.language),
                verdict: Some(e.report.verdict),
                findings: e
                    .report
                    .findings
                    .into_iter()
                    .map(FindingJson::from)
                    .collect(),
            },
            Err(why) => EvidenceJson {
                unavailable: Some(why.as_str()),
                language: None,
                verdict: None,
                findings: Vec::new(),
            },
        };
        PackJson {
            template: TemplateSummaryJson::from(&pack.template),
            reclassification: PackReclassificationJson {
                revision: r.revision,
                from: r.from.clone(),
                to: r.to.clone(),
                at: r.at,
                deadline: r.deadline,
                days_left: pack.countdown.days_left,
                expired: pack.countdown.expired,
            },
            before: pack.before.as_ref().map(revision_json),
            after: revision_json(&pack.after),
            content_unchanged: pack.content_unchanged,
            category_history: pack
                .category_history
                .iter()
                .map(|s| CategoryStepJson {
                    revision: s.revision,
                    at: s.at,
                    category: s.category.clone(),
                    correct_category: s.correct_category.clone(),
                    previous_category: s.previous_category.clone(),
                    changes: s.changes.iter().map(|c| c.as_str()).collect(),
                })
                .collect(),
            timeline: pack.timeline.iter().map(revision_json).collect(),
            observations: pack
                .observations
                .iter()
                .map(|o| ObservationJson {
                    observed_at: o.observed_at,
                    category: o.category.clone(),
                    correct_category: o.correct_category.clone(),
                })
                .collect(),
            evidence,
            appeal_text: pack.appeal_text,
            ai,
            draft: draft.map(DraftJson::from),
            generated_at: now,
        }
    }
}

/// `POST .../appeal-pack/draft` and `GET .../appeal-pack/draft`.
#[derive(Debug, Serialize)]
pub struct DraftResponse {
    /// `pending` / `running` / `done` / `failed` when there is a draft, else
    /// why none started (`disabled`, `unavailable`, `not_in_plan`,
    /// `limit_reached`, `none`).
    pub state: &'static str,
    pub draft: Option<DraftJson>,
    pub usage: UsageJson,
}

impl DraftResponse {
    pub fn new(state: &'static str, draft: Option<AppealDraft>, usage: &LintUsage) -> Self {
        DraftResponse {
            state,
            draft: draft.map(DraftJson::from),
            usage: UsageJson::from(usage),
        }
    }
}

pub fn status_str(s: ReviewStatus) -> &'static str {
    match s {
        ReviewStatus::Pending => "pending",
        ReviewStatus::Running => "running",
        ReviewStatus::Done => "done",
        ReviewStatus::Failed => "failed",
    }
}
