//! Alert and Playbook texts from the Fluent catalog (`infra-i18n`, keys
//! `alert-*` and `playbook-*` in `shared/modules/i18n/locales/*.ftl`).
//! Dates are `YYYY-MM-DD` in the Workspace time zone; Category names are
//! never translated.

use chrono::DateTime;
use chrono_tz::Tz;
use infra_i18n::{Args, Catalog, Locale};

use shared_entities::phone_quality::QualityRating;

use crate::domain::entities::alert::{Alert, AlertFacts, AlertKind, QualityFacts};
use crate::domain::entities::message::{MessageLabels, RenderedAlert, RenderedStep};
use crate::domain::entities::playbook::Playbook;
use crate::domain::repositories::AlertRenderer;

pub struct CatalogRenderer {
    catalog: std::sync::Arc<Catalog>,
}

impl CatalogRenderer {
    pub fn new(catalog: impl Into<std::sync::Arc<Catalog>>) -> Self {
        Self {
            catalog: catalog.into(),
        }
    }
}

/// Meta's Category in its product spelling (`MARKETING` -> `Marketing`).
pub fn category_name(category: &str) -> String {
    match category.to_ascii_uppercase().as_str() {
        "MARKETING" => "Marketing".into(),
        "UTILITY" => "Utility".into(),
        "AUTHENTICATION" => "Authentication".into(),
        "SERVICE" => "Service".into(),
        _ => category.to_owned(),
    }
}

/// `YYYY-MM-DD` of `unix` in `timezone` (unknown zone: UTC).
pub fn date_in(unix: i64, timezone: &str) -> String {
    let tz: Tz = timezone.parse().unwrap_or(Tz::UTC);
    DateTime::from_timestamp(unix, 0)
        .map(|t| t.with_timezone(&tz).format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

impl AlertRenderer for CatalogRenderer {
    fn render(
        &self,
        alert: &Alert,
        playbook: &Playbook,
        locale: &str,
        timezone: &str,
    ) -> RenderedAlert {
        let loc = Locale::from_tag(locale);
        let t = |key: &str, args: Args| self.catalog.render(loc, key, &args);
        let r = match &alert.facts {
            AlertFacts::Reclassification(r) => r,
            AlertFacts::Quality(q) => return self.render_quality(q, playbook, loc),
        };
        let kind = match alert.kind {
            AlertKind::ReclassificationImpending => "impending",
            // Quality Alerts carry quality facts (rendered above).
            AlertKind::ReclassificationApplied | AlertKind::QualityDowngrade => "applied",
        };
        let from = match &r.from_category {
            Some(c) => category_name(c),
            None if kind == "impending" => t("alert-category-current", Args::new()),
            None => t("alert-category-previous", Args::new()),
        };
        let to = category_name(&r.to_category);
        let template = r.template.name.clone();
        let base = || {
            Args::new()
                .str("template", template.clone())
                .str("from", from.clone())
                .str("to", to.clone())
                .str("waba", r.template.waba_id.clone())
        };

        let mut what = t(
            &format!("playbook-{}-what", playbook.variant.as_str()),
            base(),
        );
        if alert.kind == AlertKind::ReclassificationImpending {
            let when = match r.applies_at {
                Some(at) => t(
                    "playbook-applies-on",
                    Args::new().str("date", date_in(at, timezone)),
                ),
                None => t("playbook-applies-unknown", Args::new()),
            };
            what = format!("{what} {when}");
        }
        if r.first_seen {
            what = format!("{what} {}", t("playbook-first-seen", Args::new()));
        }
        let deadline = alert
            .appeal_until()
            .map(|at| date_in(at, timezone))
            .unwrap_or_default();
        let steps = playbook
            .steps
            .iter()
            .map(|s| {
                let args = Args::new().str("deadline", deadline.clone());
                RenderedStep {
                    text: t(&format!("playbook-step-{}", s.step.as_str()), args),
                    link: s.link.clone().map(|l| {
                        let label = t(&format!("playbook-link-{}", l.kind()), Args::new());
                        (l, label)
                    }),
                }
            })
            .collect();
        RenderedAlert {
            locale: loc.tag().to_owned(),
            title: t(&format!("alert-{kind}-title"), base()),
            summary: t(&format!("alert-{kind}-summary"), base()),
            what,
            why: t(
                &format!("playbook-{}-why", playbook.variant.as_str()),
                base(),
            ),
            steps,
            labels: self.labels(loc),
        }
    }
}

/// Catalog key of a Quality Rating name.
fn rating_key(r: Option<QualityRating>) -> &'static str {
    match r {
        Some(QualityRating::Green) => "alert-quality-green",
        Some(QualityRating::Yellow) => "alert-quality-yellow",
        Some(QualityRating::Red) => "alert-quality-red",
        None => "alert-quality-unrated",
    }
}

impl CatalogRenderer {
    fn labels(&self, loc: Locale) -> MessageLabels {
        let t = |key: &str| self.catalog.render(loc, key, &Args::new());
        MessageLabels {
            what: t("alert-label-what"),
            why: t("alert-label-why"),
            next_steps: t("alert-label-next-steps"),
            open_alert: t("alert-label-open"),
            footer: t("alert-email-footer"),
        }
    }

    fn render_quality(&self, q: &QualityFacts, playbook: &Playbook, loc: Locale) -> RenderedAlert {
        let t = |key: &str, args: Args| self.catalog.render(loc, key, &args);
        let number = q
            .phone
            .display_phone_number
            .clone()
            .unwrap_or_else(|| q.phone.phone_number_id.clone());
        let phone = match &q.phone.verified_name {
            Some(name) => format!("{number} ({name})"),
            None => number,
        };
        let from = t(rating_key(q.from_rating), Args::new());
        let to = t(rating_key(Some(q.to_rating)), Args::new());
        let base = || {
            Args::new()
                .str("phone", phone.clone())
                .str("from", from.clone())
                .str("to", to.clone())
                .str("waba", q.phone.waba_id.clone())
        };
        let variant = playbook.variant.as_str();
        let mut what = t(&format!("playbook-{variant}-what"), base());
        if q.first_seen {
            what = format!("{what} {}", t("playbook-quality-first-seen", Args::new()));
        }
        let steps = playbook
            .steps
            .iter()
            .map(|s| RenderedStep {
                text: t(&format!("playbook-step-{}", s.step.as_str()), Args::new()),
                link: s.link.clone().map(|l| {
                    let label = t(&format!("playbook-link-{}", l.kind()), Args::new());
                    (l, label)
                }),
            })
            .collect();
        RenderedAlert {
            locale: loc.tag().to_owned(),
            title: t("alert-quality-title", base()),
            summary: t("alert-quality-summary", base()),
            what,
            why: t(&format!("playbook-{variant}-why"), base()),
            steps,
            labels: self.labels(loc),
        }
    }
}
