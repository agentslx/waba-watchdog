//! Wire types of the `templates` HTTP API.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared_entities::entitlements::Limit;

use crate::domain::entities::lint::{
    Finding, LintLanguage, LintReport, LintRule, Part, RuleKind, Severity, Signal, Source,
    TemplateDraft, Verdict,
};
use crate::domain::entities::quota::LintUsage;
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
}

impl LintResponse {
    pub fn new(report: LintReport, usage: &LintUsage) -> Self {
        LintResponse {
            language: report.language,
            verdict: report.verdict,
            findings: report.findings.into_iter().map(FindingJson::from).collect(),
            usage: UsageJson::from(usage),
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
