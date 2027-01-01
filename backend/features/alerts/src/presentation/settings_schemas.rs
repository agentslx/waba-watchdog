//! Wire types of the Alert Threshold and Playbook editor routes (ticket
//! 40). Values are JSON `true` / `20` / `"warning"` by kind.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::entities::message::RenderedAlert;
use crate::domain::entities::playbook::PlaybookVariant;
use crate::domain::entities::playbook_content::{
    CONTENT_LOCALES, LocaleTexts, Operator, PLACEHOLDERS, PlaybookContent, PlaybookVersion,
    customized_locales,
};
use crate::domain::entities::threshold::{
    EffectiveThreshold, ThresholdDef, ThresholdKind, ThresholdValue,
};
use crate::domain::repositories::StoredThreshold;
use crate::presentation::schemas::StepJson;

/// The registry entry, as both UIs need it.
#[derive(Debug, Serialize)]
pub struct ThresholdDefJson {
    pub key: &'static str,
    pub rule: &'static str,
    /// `bool` | `int` | `choice`
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<&'static [&'static str]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    /// `count` | `minutes` | `hours` | `percent`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<&'static str>,
    pub code_default: ThresholdValue,
}

impl ThresholdDefJson {
    pub fn new(d: &'static ThresholdDef) -> Self {
        let (options, min, max, unit) = match d.kind {
            ThresholdKind::Bool { .. } => (None, None, None, None),
            ThresholdKind::Int { min, max, unit, .. } => {
                (None, Some(min), Some(max), Some(unit.as_str()))
            }
            ThresholdKind::Choice { options, .. } => (Some(options), None, None, None),
        };
        ThresholdDefJson {
            key: d.key,
            rule: d.rule,
            kind: d.kind.as_str(),
            options,
            min,
            max,
            unit,
            code_default: d.code_default(),
        }
    }
}

/// `GET /alerts/settings` item.
#[derive(Debug, Serialize)]
pub struct WorkspaceThresholdJson {
    #[serde(flatten)]
    pub def: ThresholdDefJson,
    /// What applies without a Workspace override (admin > code).
    pub default: ThresholdValue,
    #[serde(rename = "override")]
    pub override_value: Option<ThresholdValue>,
    pub value: ThresholdValue,
    /// `code` | `admin` | `workspace`
    pub source: &'static str,
}

impl WorkspaceThresholdJson {
    pub fn new(e: &EffectiveThreshold) -> Self {
        WorkspaceThresholdJson {
            def: ThresholdDefJson::new(e.def),
            default: e.default.clone(),
            override_value: e.workspace.clone(),
            value: e.value.clone(),
            source: e.source.as_str(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WorkspaceSettingsJson {
    pub thresholds: Vec<WorkspaceThresholdJson>,
    /// The caller may change them (the Workspace owner).
    pub can_edit: bool,
}

#[derive(Debug, Serialize)]
pub struct OneWorkspaceThresholdJson {
    pub threshold: WorkspaceThresholdJson,
}

/// Body of the PUT routes. `value: null` clears; a missing `value` is a
/// 400 `invalid_body`.
#[derive(Debug, Deserialize)]
pub struct SetThresholdBody {
    pub value: Value,
    #[serde(default)]
    pub reason: Option<String>,
}

impl SetThresholdBody {
    /// `Ok(None)` = clear; `Err` = not a value of any kind.
    pub fn value(&self) -> Result<Option<ThresholdValue>, serde_json::Error> {
        match &self.value {
            Value::Null => Ok(None),
            v => serde_json::from_value(v.clone()).map(Some),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AdminValueJson {
    pub value: ThresholdValue,
    pub updated_at: i64,
    pub updated_by: Operator,
    pub reason: Option<String>,
}

/// `GET /alerts/admin/thresholds` item.
#[derive(Debug, Serialize)]
pub struct AdminThresholdJson {
    #[serde(flatten)]
    pub def: ThresholdDefJson,
    pub admin: Option<AdminValueJson>,
    pub value: ThresholdValue,
    /// `code` | `admin`
    pub source: &'static str,
}

impl AdminThresholdJson {
    pub fn new(e: &EffectiveThreshold, rows: &[StoredThreshold]) -> Self {
        let admin = e.admin.as_ref().and_then(|_| {
            rows.iter()
                .find(|r| r.key == e.def.key)
                .map(|r| AdminValueJson {
                    value: r.value.clone(),
                    updated_at: r.updated_at,
                    updated_by: r.updated_by.clone(),
                    reason: r.reason.clone(),
                })
        });
        AdminThresholdJson {
            def: ThresholdDefJson::new(e.def),
            admin,
            value: e.default.clone(),
            source: e.default_source.as_str(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AdminThresholdsJson {
    pub items: Vec<AdminThresholdJson>,
}

#[derive(Debug, Serialize)]
pub struct OneAdminThresholdJson {
    pub threshold: AdminThresholdJson,
}

fn step_keys(v: PlaybookVariant) -> Vec<&'static str> {
    v.steps().iter().map(|s| s.key()).collect()
}

/// `GET /alerts/admin/playbooks` item.
#[derive(Debug, Serialize)]
pub struct PlaybookSummaryJson {
    pub variant: &'static str,
    pub alert_type: &'static str,
    pub steps: Vec<&'static str>,
    /// Newest saved version (`None`: never edited).
    pub version: Option<u32>,
    pub customized_locales: Vec<String>,
    pub updated_at: Option<i64>,
    pub updated_by: Option<Operator>,
}

impl PlaybookSummaryJson {
    pub fn new(variant: PlaybookVariant, current: Option<&PlaybookVersion>) -> Self {
        PlaybookSummaryJson {
            variant: variant.key(),
            alert_type: variant.alert_kind().as_str(),
            steps: step_keys(variant),
            version: current.map(|c| c.version),
            customized_locales: current
                .map(|c| customized_locales(&c.content))
                .unwrap_or_default(),
            updated_at: current.map(|c| c.at),
            updated_by: current.map(|c| c.by.clone()),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PlaybookListJson {
    pub locales: [&'static str; 6],
    pub items: Vec<PlaybookSummaryJson>,
}

#[derive(Debug, Serialize)]
pub struct HistoryJson {
    pub version: u32,
    pub at: i64,
    pub by: Operator,
    pub reason: Option<String>,
    pub customized_locales: Vec<String>,
}

/// `GET /alerts/admin/playbooks/{variant}`.
#[derive(Debug, Serialize)]
pub struct PlaybookDetailJson {
    pub variant: &'static str,
    pub alert_type: &'static str,
    pub steps: Vec<&'static str>,
    pub placeholders: &'static [&'static str],
    pub locales: [&'static str; 6],
    pub version: Option<u32>,
    /// Built-in texts per locale, placeholders as `{name}`.
    pub built_in: BTreeMap<&'static str, LocaleTexts>,
    /// The operator's texts of the current version (missing = built-in).
    pub content: PlaybookContent,
    /// Newest first.
    pub history: Vec<HistoryJson>,
}

impl PlaybookDetailJson {
    pub fn new(
        variant: PlaybookVariant,
        built_in: BTreeMap<&'static str, LocaleTexts>,
        history: &[PlaybookVersion],
    ) -> Self {
        let current = history.first();
        PlaybookDetailJson {
            variant: variant.key(),
            alert_type: variant.alert_kind().as_str(),
            steps: step_keys(variant),
            placeholders: &PLACEHOLDERS,
            locales: CONTENT_LOCALES,
            version: current.map(|c| c.version),
            built_in,
            content: current.map(|c| c.content.clone()).unwrap_or_default(),
            history: history
                .iter()
                .map(|v| HistoryJson {
                    version: v.version,
                    at: v.at,
                    by: v.by.clone(),
                    reason: v.reason.clone(),
                    customized_locales: customized_locales(&v.content),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SavePlaybookBody {
    pub content: PlaybookContent,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub base_version: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct PreviewBody {
    #[serde(default)]
    pub content: PlaybookContent,
    pub locale: String,
}

#[derive(Debug, Serialize)]
pub struct PreviewLabelsJson {
    pub what: String,
    pub why: String,
    pub next_steps: String,
}

/// `POST /alerts/admin/playbooks/{variant}/preview`.
#[derive(Debug, Serialize)]
pub struct PreviewJson {
    pub locale: String,
    pub title: String,
    pub summary: String,
    pub what: String,
    pub why: String,
    pub steps: Vec<StepJson>,
    pub labels: PreviewLabelsJson,
}

impl PreviewJson {
    pub fn new(r: &RenderedAlert) -> Self {
        let playbook = crate::presentation::schemas::PlaybookJson::new(r);
        PreviewJson {
            locale: r.locale.clone(),
            title: r.title.clone(),
            summary: r.summary.clone(),
            what: playbook.what,
            why: playbook.why,
            steps: playbook.steps,
            labels: PreviewLabelsJson {
                what: r.labels.what.clone(),
                why: r.labels.why.clone(),
                next_steps: r.labels.next_steps.clone(),
            },
        }
    }
}
