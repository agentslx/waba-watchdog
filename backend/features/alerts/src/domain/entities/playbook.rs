//! Playbook: per-Alert-type guidance (what happened, why it matters, next
//! steps with deep links). The domain picks the variant and the steps; the
//! texts are catalog keys rendered per locale (`infra-i18n`, keys
//! `alert-*` / `playbook-*`), so the app and every Channel show the same
//! words. The operator can replace those texts per locale in the admin
//! portal ([`PlaybookContent`], versioned); an Alert keeps the version that
//! was current when it was created ([`Alert::playbook_version`]).

use crate::domain::entities::alert::{Alert, AlertKind};
pub use crate::domain::entities::playbook_content::PlaybookContent;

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
}

impl PlaybookVariant {
    pub const ALL: [PlaybookVariant; 4] = [
        PlaybookVariant::ImpendingMarketing,
        PlaybookVariant::ImpendingOther,
        PlaybookVariant::AppliedMarketing,
        PlaybookVariant::AppliedOther,
    ];

    /// Wire and storage name (`impending_marketing`, ...).
    pub fn key(self) -> &'static str {
        match self {
            Self::ImpendingMarketing => "impending_marketing",
            Self::ImpendingOther => "impending_other",
            Self::AppliedMarketing => "applied_marketing",
            Self::AppliedOther => "applied_other",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.key() == key)
    }

    /// The Alert type it belongs to.
    pub fn alert_kind(self) -> AlertKind {
        match self {
            Self::ImpendingMarketing | Self::ImpendingOther => AlertKind::ReclassificationImpending,
            Self::AppliedMarketing | Self::AppliedOther => AlertKind::ReclassificationApplied,
        }
    }

    /// Its next steps, in order.
    pub fn steps(self) -> &'static [Step] {
        match self {
            Self::ImpendingMarketing => &[
                Step::LintWording,
                Step::SplitPromotion,
                Step::ReviewTemplate,
                Step::ExpectCost,
            ],
            Self::ImpendingOther | Self::AppliedOther => &[Step::ReviewTemplate, Step::ConfirmUse],
            Self::AppliedMarketing => &[
                Step::ReviewTemplate,
                Step::Appeal,
                Step::ResubmitRewrite,
                Step::ExpectCost,
                Step::WatchFrequencyCap,
            ],
        }
    }

    /// Catalog name (`playbook-<name>-what`, `playbook-<name>-why`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImpendingMarketing => "impending-marketing",
            Self::ImpendingOther => "impending-other",
            Self::AppliedMarketing => "applied-marketing",
            Self::AppliedOther => "applied-other",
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
}

impl Step {
    pub const ALL: [Step; 8] = [
        Step::LintWording,
        Step::SplitPromotion,
        Step::ReviewTemplate,
        Step::Appeal,
        Step::ResubmitRewrite,
        Step::ExpectCost,
        Step::WatchFrequencyCap,
        Step::ConfirmUse,
    ];

    /// Wire and storage name (`lint_wording`, ...).
    pub fn key(self) -> &'static str {
        match self {
            Self::LintWording => "lint_wording",
            Self::SplitPromotion => "split_promotion",
            Self::ReviewTemplate => "review_template",
            Self::Appeal => "appeal",
            Self::ResubmitRewrite => "resubmit_rewrite",
            Self::ExpectCost => "expect_cost",
            Self::WatchFrequencyCap => "watch_frequency_cap",
            Self::ConfirmUse => "confirm_use",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// Catalog name (`playbook-step-<name>`).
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
        }
    }

    /// Catalog name of the link label (`playbook-link-<name>`) and wire kind.
    pub fn kind(&self) -> &'static str {
        match self {
            DeepLink::TemplateDetail { .. } => "template",
            DeepLink::Lint { .. } => "lint",
            DeepLink::AppealPack { .. } => "appeal",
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
    /// The operator's texts (admin portal) that replace the built-in ones,
    /// per locale and field; `None` = built-in only.
    pub custom: Option<PlaybookContent>,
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

/// The variant of one Alert.
pub fn variant_for(alert: &Alert) -> PlaybookVariant {
    let marketing = alert.reclassification().to_is("MARKETING");
    match (alert.kind, marketing) {
        (AlertKind::ReclassificationImpending, true) => PlaybookVariant::ImpendingMarketing,
        (AlertKind::ReclassificationImpending, false) => PlaybookVariant::ImpendingOther,
        (AlertKind::ReclassificationApplied, true) => PlaybookVariant::AppliedMarketing,
        (AlertKind::ReclassificationApplied, false) => PlaybookVariant::AppliedOther,
    }
}

/// The built-in Playbook of one Alert (no operator texts; see
/// `usecases::playbook::playbook_of`).
pub fn playbook_for(alert: &Alert) -> Playbook {
    let r = alert.reclassification();
    let id = safe_id(&r.template.template_id);
    let link = |step: Step| {
        let template_id = id.clone()?;
        Some(match step {
            Step::LintWording | Step::ResubmitRewrite => DeepLink::Lint { template_id },
            Step::ReviewTemplate => DeepLink::TemplateDetail { template_id },
            Step::Appeal => DeepLink::AppealPack {
                template_id,
                revision: r.revision,
            },
            Step::SplitPromotion
            | Step::ExpectCost
            | Step::WatchFrequencyCap
            | Step::ConfirmUse => return None,
        })
    };
    let variant = variant_for(alert);
    Playbook {
        variant,
        steps: variant
            .steps()
            .iter()
            .map(|&step| PlaybookStep {
                step,
                link: link(step),
            })
            .collect(),
        custom: None,
    }
}
