//! Operator Playbook texts (admin portal): per variant, per locale, per
//! field (`what`, `why`, one text per step). A field that is not set uses
//! the built-in catalog text of that locale, so the built-in Playbook is
//! always the fallback (also for a locale the operator did not edit).
//!
//! Texts are plain text with placeholders `{template}`, `{from}`, `{to}`,
//! `{waba}`, `{deadline}`, `{phone}` (filled per Alert; `{deadline}` = the
//! appeal deadline of an Applied Reclassification, `{phone}` = the Phone
//! Number of a quality Alert, `{template}` empty there; empty otherwise). Every save is
//! a new immutable [`PlaybookVersion`]; Alerts keep the version current at
//! their creation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared_entities::budget::{BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};
use shared_entities::frequency_cap::FrequencyCapCounted;
use shared_entities::phone_quality::{PhoneQualityChanged, QualityChangeKind, QualityRating};
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

use crate::domain::entities::alert::Alert;
use crate::domain::entities::playbook::{PlaybookVariant, Step};

/// Locales the operator writes (the app's launch locales).
pub const CONTENT_LOCALES: [&str; 6] = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];
/// Placeholders a text may use.
pub const PLACEHOLDERS: [&str; 11] = [
    "template", "from", "to", "waba", "deadline", "phone", "budget", "spent", "percent", "date",
    "scope",
];
/// Longest text (characters).
pub const MAX_TEXT_CHARS: usize = 1000;

/// The operator's texts of one locale; `None` / missing step = built-in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleTexts {
    #[serde(default)]
    pub what: Option<String>,
    #[serde(default)]
    pub why: Option<String>,
    /// By step key (`lint_wording`, ...).
    #[serde(default)]
    pub steps: BTreeMap<String, String>,
}

impl LocaleTexts {
    pub fn is_empty(&self) -> bool {
        self.what.is_none() && self.why.is_none() && self.steps.is_empty()
    }

    pub fn step(&self, step: Step) -> Option<&str> {
        self.steps.get(step.key()).map(String::as_str)
    }
}

/// Operator texts by locale tag (one of [`CONTENT_LOCALES`]).
pub type PlaybookContent = BTreeMap<String, LocaleTexts>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContentError {
    #[error("unknown locale")]
    UnknownLocale,
    #[error("step not in this Playbook")]
    UnknownStep,
    #[error("unknown placeholder")]
    UnknownPlaceholder,
    #[error("text too long")]
    TooLong,
    /// Control characters (other than line breaks and tabs).
    #[error("invalid text")]
    Invalid,
}

/// Checks one text (already trimmed).
fn check_text(text: &str) -> Result<(), ContentError> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(ContentError::TooLong);
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(ContentError::Invalid);
    }
    // Every brace must be part of `{known}`.
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        if rest[i..].starts_with('}') {
            return Err(ContentError::UnknownPlaceholder);
        }
        let after = &rest[i + 1..];
        let Some(end) = after.find('}') else {
            return Err(ContentError::UnknownPlaceholder);
        };
        if !PLACEHOLDERS.contains(&&after[..end]) {
            return Err(ContentError::UnknownPlaceholder);
        }
        rest = &after[end + 1..];
    }
    Ok(())
}

fn clean(text: Option<String>) -> Result<Option<String>, ContentError> {
    match text.map(|t| t.trim().replace("\r\n", "\n")) {
        Some(t) if !t.is_empty() => {
            check_text(&t)?;
            Ok(Some(t))
        }
        _ => Ok(None),
    }
}

/// Validated content for `variant`: texts trimmed, empty ones dropped (=
/// built-in), empty locales dropped.
pub fn normalize(
    variant: PlaybookVariant,
    content: PlaybookContent,
) -> Result<PlaybookContent, ContentError> {
    let mut out = PlaybookContent::new();
    for (locale, texts) in content {
        if !CONTENT_LOCALES.contains(&locale.as_str()) {
            return Err(ContentError::UnknownLocale);
        }
        let mut steps = BTreeMap::new();
        for (key, text) in texts.steps {
            let step = Step::parse(&key).ok_or(ContentError::UnknownStep)?;
            if !variant.steps().contains(&step) {
                return Err(ContentError::UnknownStep);
            }
            if let Some(t) = clean(Some(text))? {
                steps.insert(key, t);
            }
        }
        let texts = LocaleTexts {
            what: clean(texts.what)?,
            why: clean(texts.why)?,
            steps,
        };
        if !texts.is_empty() {
            out.insert(locale, texts);
        }
    }
    Ok(out)
}

/// Locales with at least one operator text.
pub fn customized_locales(content: &PlaybookContent) -> Vec<String> {
    CONTENT_LOCALES
        .iter()
        .filter(|l| content.get(**l).is_some_and(|t| !t.is_empty()))
        .map(|l| (*l).to_owned())
        .collect()
}

/// Fills the placeholders of a checked text.
pub fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match values.iter().find(|(n, _)| *n == name) {
                    Some((_, v)) => out.push_str(v),
                    None => out.push_str(&rest[i..i + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Who saved a version (the operator).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operator {
    pub id: String,
    pub email: String,
}

/// One saved state of a variant's texts. Version numbers start at 1 and
/// grow by one per save; an empty `content` means built-in again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookVersion {
    /// [`PlaybookVariant::key`].
    pub variant: String,
    pub version: u32,
    pub content: PlaybookContent,
    pub at: i64,
    pub by: Operator,
    pub reason: Option<String>,
}

/// A made-up Alert of `variant` for the editor preview (Template
/// `order_update`, WABA `1001`, Utility -> Marketing / Utility; quality:
/// Phone Number `+1 555 0100`, GREEN -> YELLOW / RED).
pub fn sample_alert(variant: PlaybookVariant, now: i64) -> Alert {
    let id = format!("{:010}preview", now.max(0));
    if matches!(
        variant,
        PlaybookVariant::BudgetWarning | PlaybookVariant::BudgetExceeded
    ) {
        let threshold = if variant == PlaybookVariant::BudgetExceeded {
            BudgetThresholdLevel::Exceeded
        } else {
            BudgetThresholdLevel::Warning
        };
        let percent = if threshold == BudgetThresholdLevel::Exceeded {
            100
        } else {
            80
        };
        let s = BudgetThresholdReached {
            workspace_id: "preview".into(),
            local_date: "2027-01-15".into(),
            scope: BudgetScope::Workspace,
            waba_id: None,
            threshold,
            threshold_percent: percent,
            budget_currency: "USD".into(),
            budget_micros: 100_000_000,
            spent_micros: 82_400_000,
            conversion_missing: false,
            detected_at: now,
        };
        return Alert::from_budget(id, "preview", &s, now);
    }
    if variant == PlaybookVariant::FrequencyCap {
        let s = FrequencyCapCounted {
            workspace_id: "preview".into(),
            waba_id: "1001".into(),
            occurred_at: now,
            window_start: now - now.rem_euclid(900),
            window_minutes: 15,
            count: 20,
        };
        return Alert::from_frequency_cap(id, "preview", &s, now);
    }
    let to_rating = match variant {
        PlaybookVariant::QualityYellow => Some(QualityRating::Yellow),
        PlaybookVariant::QualityRed => Some(QualityRating::Red),
        _ => None,
    };
    if let Some(to_rating) = to_rating {
        let s = PhoneQualityChanged {
            workspace_id: "preview".into(),
            waba_id: "1001".into(),
            phone_number_id: "2001".into(),
            display_phone_number: Some("+1 555 0100".into()),
            verified_name: Some("Acme".into()),
            kind: QualityChangeKind::Downgrade,
            from_rating: Some(QualityRating::Green),
            to_rating,
            detected_at: now,
            revision: 1,
            first_seen: false,
        };
        return Alert::from_quality(id, "preview", &s, Some(QualityRating::Green), now);
    }
    let (kind, from, to) = match variant {
        PlaybookVariant::ImpendingMarketing => {
            (ReclassificationKind::Impending, "UTILITY", "MARKETING")
        }
        PlaybookVariant::ImpendingOther => {
            (ReclassificationKind::Impending, "MARKETING", "UTILITY")
        }
        PlaybookVariant::AppliedMarketing => {
            (ReclassificationKind::Applied, "UTILITY", "MARKETING")
        }
        PlaybookVariant::AppliedOther
        | PlaybookVariant::QualityYellow
        | PlaybookVariant::QualityRed
        | PlaybookVariant::BudgetWarning
        | PlaybookVariant::BudgetExceeded
        | PlaybookVariant::FrequencyCap => (ReclassificationKind::Applied, "MARKETING", "UTILITY"),
    };
    let s = ReclassificationDetected {
        workspace_id: "preview".into(),
        waba_id: "1001".into(),
        template_id: "1000000001".into(),
        template_name: "order_update".into(),
        language: Some("en_US".into()),
        kind,
        from_category: Some(from.into()),
        to_category: to.into(),
        applies_at: (kind == ReclassificationKind::Impending).then_some(now + 86_400),
        detected_at: now,
        revision: 1,
        first_seen: false,
        cost_impact: None,
        cost_impact_unknown: None,
    };
    Alert::from_reclassification(id, "preview", &s, now)
}
