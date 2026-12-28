//! Playbook: per-Alert-type guidance (what happened, why it matters, next
//! steps with deep links). The domain picks the variant and the steps; the
//! texts are catalog keys rendered per locale (`infra-i18n`, keys
//! `alert-*` / `playbook-*`), so the app and every Channel show the same
//! words.

use shared_entities::phone_quality::QualityRating;

use crate::domain::entities::alert::{Alert, AlertFacts, AlertKind, QualityFacts};

/// Which texts a Playbook uses. Each variant has `what` and `why` texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybookVariant {
    /// Impending move to Marketing: act before it applies.
    ImpendingMarketing,
    /// Impending move to another Category (Utility, Authentication).
    ImpendingOther,
    /// Applied move to Marketing: appeal, rewrite, budget.
    AppliedMarketing,
    /// Applied move to another Category.
    AppliedOther,
    /// Quality Rating down to YELLOW (Medium).
    QualityYellow,
    /// Quality Rating down to RED (Low).
    QualityRed,
}

impl PlaybookVariant {
    /// Catalog name (`playbook-<name>-what`, `playbook-<name>-why`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImpendingMarketing => "impending-marketing",
            Self::ImpendingOther => "impending-other",
            Self::AppliedMarketing => "applied-marketing",
            Self::AppliedOther => "applied-other",
            Self::QualityYellow => "quality-yellow",
            Self::QualityRed => "quality-red",
        }
    }
}

/// A next step. Catalog `playbook-step-<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Run a Lint on the Template's wording.
    LintWording,
    /// Move the promotional part into its own Marketing Template.
    SplitPromotion,
    /// Look at the Template, its history and snapshots.
    ReviewTemplate,
    /// Appeal with Meta before the deadline.
    Appeal,
    /// Submit a Utility-safe rewrite as a new Template.
    ResubmitRewrite,
    /// Expect higher cost per message, check Budgets.
    ExpectCost,
    /// Watch for Frequency-Cap Failures (per-user marketing cap).
    WatchFrequencyCap,
    /// Nothing urgent: check the Template still fits its use.
    ConfirmUse,
    /// Find what was sent just before the drop (Templates, campaigns).
    ReviewRecentSends,
    /// Pause or slow down Marketing sends, above all to cold lists.
    PauseColdSends,
    /// Send only to users who opted in; make opting out easy.
    CheckOptIn,
    /// Read Meta's quality details in WhatsApp Manager.
    CheckQualityInsights,
    /// Look at the Phone Number and its rating here.
    ReviewPhoneNumber,
}

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LintWording => "lint-wording",
            Self::SplitPromotion => "split-promotion",
            Self::ReviewTemplate => "review-template",
            Self::Appeal => "appeal",
            Self::ResubmitRewrite => "resubmit-rewrite",
            Self::ExpectCost => "expect-cost",
            Self::WatchFrequencyCap => "watch-frequency-cap",
            Self::ConfirmUse => "confirm-use",
            Self::ReviewRecentSends => "review-recent-sends",
            Self::PauseColdSends => "pause-cold-sends",
            Self::CheckOptIn => "check-opt-in",
            Self::CheckQualityInsights => "check-quality-insights",
            Self::ReviewPhoneNumber => "review-phone-number",
        }
    }
}

/// An in-app page a step points to (the app path is built in
/// presentation / the renderer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLink {
    /// `/templates/view/?id=<template id>`
    TemplateDetail { template_id: String },
    /// `/templates/lint/?template=<template id>`
    Lint { template_id: String },
    /// `/templates/appeal/?id=<template id>&revision=<n>` (Appeal Pack).
    AppealPack { template_id: String, revision: u32 },
    /// `/settings/#phone-<phone number id>` (the Phone Number in the
    /// connections list, with its Quality Rating).
    PhoneNumber { phone_number_id: String },
}

impl DeepLink {
    /// App path without the locale prefix.
    pub fn path(&self) -> String {
        match self {
            DeepLink::TemplateDetail { template_id } => {
                format!("/templates/view/?id={template_id}")
            }
            DeepLink::Lint { template_id } => format!("/templates/lint/?template={template_id}"),
            DeepLink::AppealPack {
                template_id,
                revision,
            } => format!("/templates/appeal/?id={template_id}&revision={revision}"),
            DeepLink::PhoneNumber { phone_number_id } => {
                format!("/settings/#phone-{phone_number_id}")
            }
        }
    }

    /// Catalog name of the link label (`playbook-link-<name>`) and wire kind.
    pub fn kind(&self) -> &'static str {
        match self {
            DeepLink::TemplateDetail { .. } => "template",
            DeepLink::Lint { .. } => "lint",
            DeepLink::AppealPack { .. } => "appeal",
            DeepLink::PhoneNumber { .. } => "phone_number",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybookStep {
    pub step: Step,
    pub link: Option<DeepLink>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playbook {
    pub variant: PlaybookVariant,
    pub steps: Vec<PlaybookStep>,
}

impl Playbook {
    /// Distinct deep links in step order (email buttons).
    pub fn links(&self) -> Vec<DeepLink> {
        let mut out: Vec<DeepLink> = Vec::new();
        for l in self.steps.iter().filter_map(|s| s.link.clone()) {
            if !out.contains(&l) {
                out.push(l);
            }
        }
        out
    }
}

/// Template ids are Meta's numeric strings; anything else gets no deep link
/// (never a link built from unexpected text).
fn safe_id(id: &str) -> Option<String> {
    ((1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

fn step(step: Step, link: Option<DeepLink>) -> PlaybookStep {
    PlaybookStep { step, link }
}

/// The Playbook of a quality Alert.
fn quality_playbook(q: &QualityFacts) -> Playbook {
    let phone = safe_id(&q.phone.phone_number_id)
        .map(|phone_number_id| DeepLink::PhoneNumber { phone_number_id });
    let variant = match q.to_rating {
        QualityRating::Red => PlaybookVariant::QualityRed,
        _ => PlaybookVariant::QualityYellow,
    };
    let mut steps = vec![
        step(Step::ReviewRecentSends, None),
        step(Step::PauseColdSends, None),
        step(Step::CheckOptIn, None),
        step(Step::CheckQualityInsights, None),
        step(Step::ReviewPhoneNumber, phone),
    ];
    if q.to_rating == QualityRating::Yellow {
        // Medium: watch first, no need to stop campaigns yet.
        steps.retain(|s| s.step != Step::PauseColdSends);
    }
    Playbook { variant, steps }
}

/// The Playbook of one Alert.
pub fn playbook_for(alert: &Alert) -> Playbook {
    let r = match &alert.facts {
        AlertFacts::Reclassification(r) => r,
        AlertFacts::Quality(q) => return quality_playbook(q),
    };
    let id = safe_id(&r.template.template_id);
    let detail = id
        .clone()
        .map(|template_id| DeepLink::TemplateDetail { template_id });
    let lint = id.clone().map(|template_id| DeepLink::Lint { template_id });
    let appeal = id.map(|template_id| DeepLink::AppealPack {
        template_id,
        revision: r.revision,
    });
    let marketing = r.to_is("MARKETING");
    let (variant, steps) = match (alert.kind, marketing) {
        (AlertKind::ReclassificationImpending, true) => (
            PlaybookVariant::ImpendingMarketing,
            vec![
                step(Step::LintWording, lint),
                step(Step::SplitPromotion, None),
                step(Step::ReviewTemplate, detail),
                step(Step::ExpectCost, None),
            ],
        ),
        (AlertKind::ReclassificationImpending, false) => (
            PlaybookVariant::ImpendingOther,
            vec![
                step(Step::ReviewTemplate, detail),
                step(Step::ConfirmUse, None),
            ],
        ),
        (AlertKind::ReclassificationApplied, true) => (
            PlaybookVariant::AppliedMarketing,
            vec![
                step(Step::ReviewTemplate, detail),
                step(Step::Appeal, appeal),
                step(Step::ResubmitRewrite, lint),
                step(Step::ExpectCost, None),
                step(Step::WatchFrequencyCap, None),
            ],
        ),
        (AlertKind::ReclassificationApplied, false) | (AlertKind::QualityDowngrade, _) => (
            PlaybookVariant::AppliedOther,
            vec![
                step(Step::ReviewTemplate, detail),
                step(Step::ConfirmUse, None),
            ],
        ),
    };
    Playbook { variant, steps }
}
