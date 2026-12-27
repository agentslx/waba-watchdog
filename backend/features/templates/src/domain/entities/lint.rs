//! Lint: a review of a Template draft that flags wording likely to be
//! classified Marketing and suggests Utility-safe rewrites (CONTEXT.md).
//!
//! Shape: a [`LintReport`] is a list of [`Finding`]s, each with a
//! [`Source`] (`rules` or `llm`, the AI Lint review), a [`Signal`]
//! (why it sounds like Marketing; the app translates it), the exact phrase
//! ([`Location`] offsets) and a rewrite in the Template's language. The
//! [`Verdict`] is computed from all findings, whatever their source.
//!
//! Offsets are Unicode scalar values (Rust `char`s, JS `Array.from`), end
//! exclusive, inside the text of one part of the draft.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Languages Lint has rules for (the 6 launch languages). Tags match the
/// app locales; Meta's Template language codes map onto them in [`parse`].
///
/// [`parse`]: LintLanguage::parse
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LintLanguage {
    En,
    Es,
    Pt,
    Id,
    Zh,
    Vi,
}

impl Serialize for LintLanguage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LintLanguage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let tag = String::deserialize(d)?;
        LintLanguage::parse(&tag)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown lint language {tag}")))
    }
}

impl LintLanguage {
    pub const ALL: [LintLanguage; 6] = [
        LintLanguage::En,
        LintLanguage::Es,
        LintLanguage::Pt,
        LintLanguage::Id,
        LintLanguage::Zh,
        LintLanguage::Vi,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            LintLanguage::En => "en",
            LintLanguage::Es => "es-419",
            LintLanguage::Pt => "pt-BR",
            LintLanguage::Id => "id",
            LintLanguage::Zh => "zh-CN",
            LintLanguage::Vi => "vi",
        }
    }

    /// App tags (`es-419`) and Meta Template codes (`es_MX`, `pt_BR`,
    /// `zh_CN`, `en_US`, ...) by their primary language.
    pub fn parse(tag: &str) -> Option<Self> {
        let lower = tag.trim().to_ascii_lowercase().replace('_', "-");
        let primary = lower.split('-').next().unwrap_or("");
        match primary {
            "en" => Some(LintLanguage::En),
            "es" => Some(LintLanguage::Es),
            "pt" => Some(LintLanguage::Pt),
            "id" | "in" => Some(LintLanguage::Id),
            "zh" => Some(LintLanguage::Zh),
            "vi" => Some(LintLanguage::Vi),
            _ => None,
        }
    }

    /// Words are separated by spaces (phrases match on word boundaries).
    /// Chinese is not: phrases match anywhere.
    pub fn spaced(self) -> bool {
        self != LintLanguage::Zh
    }
}

/// How a rule finds text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// `terms` are phrases; case-insensitive, whole words (not in Chinese).
    Phrase,
    /// `terms` are regular expressions (case-insensitive for ASCII letters).
    Pattern,
    /// More than `threshold` emojis in the draft flags each emoji.
    Emoji,
    /// A link that contains one of `terms` (shorteners, campaign tags).
    Url,
    /// A variable (`{{1}}`, `{{name}}`) without a sample.
    VariableSample,
}

impl RuleKind {
    pub const ALL: [RuleKind; 5] = [
        RuleKind::Phrase,
        RuleKind::Pattern,
        RuleKind::Emoji,
        RuleKind::Url,
        RuleKind::VariableSample,
    ];

    /// Kinds that need at least one term.
    pub fn needs_terms(self) -> bool {
        matches!(self, RuleKind::Phrase | RuleKind::Pattern | RuleKind::Url)
    }
}

/// Why a finding sounds like Marketing. The app explains each one in the UI
/// language (`lint.signals.<signal>`); new sources may add values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Promotion,
    Discount,
    CallToAction,
    Urgency,
    Emoji,
    Url,
    VariableSample,
}

impl Signal {
    pub const ALL: [Signal; 7] = [
        Signal::Promotion,
        Signal::Discount,
        Signal::CallToAction,
        Signal::Urgency,
        Signal::Emoji,
        Signal::Url,
        Signal::VariableSample,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    Medium,
    High,
}

/// One Lint rule of one language, edited by the operator in admin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintRule {
    /// Slug, unique per language (`[a-z0-9][a-z0-9-]*`, at most 48).
    pub id: String,
    pub language: LintLanguage,
    pub kind: RuleKind,
    pub signal: Signal,
    pub severity: Severity,
    pub enabled: bool,
    /// Phrases (`phrase`), regular expressions (`pattern`) or link parts
    /// (`url`). Unused by `emoji` and `variable_sample`.
    pub terms: Vec<String>,
    /// `emoji`: how many emojis are fine. Unused otherwise.
    pub threshold: u32,
    /// Utility-safe rewrite, in the rule's language.
    pub rewrite: String,
    /// Extra explanation from the operator, in the rule's language.
    pub note: Option<String>,
    /// Unix seconds; 0 for the seeded defaults.
    pub updated_at: i64,
    /// Operator email; `None` for the seeded defaults.
    pub updated_by: Option<String>,
}

/// A Template draft as the user pasted it. `samples` maps a variable name
/// (`"1"`, `"order_id"`) to its sample value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateDraft {
    pub header: Option<String>,
    pub body: String,
    pub footer: Option<String>,
    pub buttons: Vec<String>,
    pub samples: BTreeMap<String, String>,
}

/// Meta's limits for Template parts (characters).
pub const MAX_HEADER: usize = 60;
pub const MAX_BODY: usize = 1024;
pub const MAX_FOOTER: usize = 60;
pub const MAX_BUTTON: usize = 25;
pub const MAX_BUTTONS: usize = 10;
/// Our limits for samples.
pub const MAX_SAMPLE: usize = 200;
pub const MAX_SAMPLES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DraftError {
    #[error("the body is empty")]
    EmptyBody,
    #[error("a part is longer than Meta allows")]
    TooLong,
    #[error("too many buttons or samples")]
    TooMany,
}

impl TemplateDraft {
    pub fn validate(&self) -> Result<(), DraftError> {
        let len = |s: &str| s.chars().count();
        if self.body.trim().is_empty() {
            return Err(DraftError::EmptyBody);
        }
        if self.buttons.len() > MAX_BUTTONS || self.samples.len() > MAX_SAMPLES {
            return Err(DraftError::TooMany);
        }
        let too_long = len(&self.body) > MAX_BODY
            || self.header.as_deref().is_some_and(|h| len(h) > MAX_HEADER)
            || self.footer.as_deref().is_some_and(|f| len(f) > MAX_FOOTER)
            || self.buttons.iter().any(|b| len(b) > MAX_BUTTON)
            || self
                .samples
                .iter()
                .any(|(k, v)| len(k) > MAX_SAMPLE || len(v) > MAX_SAMPLE);
        if too_long {
            return Err(DraftError::TooLong);
        }
        Ok(())
    }
}

/// Where in the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Header,
    Body,
    Footer,
    Button,
    Sample,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Location {
    pub part: Part,
    /// `button`: index in `buttons`.
    pub index: Option<usize>,
    /// `sample`: the variable name.
    pub variable: Option<String>,
    /// Char offsets in that part's text, end exclusive.
    pub start: usize,
    pub end: usize,
}

/// Who produced a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The rule engine (`run_lint`).
    Rules,
    /// The AI Lint review (`llm_review`), checked against the draft.
    Llm,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub source: Source,
    /// The rule that matched (`rules` findings).
    pub rule_id: Option<String>,
    pub signal: Signal,
    pub severity: Severity,
    pub location: Location,
    /// The flagged text, exactly as in the draft.
    pub text: String,
    pub rewrite: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// No finding.
    LooksUtility,
    /// Only low or medium findings.
    NeedsReview,
    /// At least one high finding.
    LikelyMarketing,
}

impl Verdict {
    pub fn of(findings: &[Finding]) -> Self {
        match findings.iter().map(|f| f.severity).max() {
            None => Verdict::LooksUtility,
            Some(Severity::High) => Verdict::LikelyMarketing,
            Some(_) => Verdict::NeedsReview,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintReport {
    pub language: LintLanguage,
    pub verdict: Verdict,
    /// Sorted by part (header, body, footer, buttons, samples), then offset.
    pub findings: Vec<Finding>,
}
