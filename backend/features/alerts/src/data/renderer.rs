//! Alert and Playbook texts from the Fluent catalog (`infra-i18n`, keys
//! `alert-*` and `playbook-*` in `shared/modules/i18n/locales/*.ftl`).
//! Dates are `YYYY-MM-DD` in the Workspace time zone; Category names are
//! never translated.

use chrono::DateTime;
use chrono_tz::Tz;
use infra_i18n::{Args, Catalog, Locale};

use crate::domain::entities::alert::Severity;
use crate::domain::entities::alert::{Alert, AlertKind};
use crate::domain::entities::message::{
    AppLink, MessageEvent, MessageLabels, MessageLink, OutgoingMessage, RenderedAlert, RenderedStep,
};
use crate::domain::entities::playbook::{Playbook, PlaybookVariant};
use crate::domain::entities::playbook_content::{LocaleTexts, fill};
use crate::domain::repositories::{AlertRenderer, ChannelTexts};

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
        let r = alert.reclassification();
        let kind = match alert.kind {
            AlertKind::ReclassificationImpending => "impending",
            AlertKind::ReclassificationApplied => "applied",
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

        // Operator texts of this locale (admin portal) replace the built-in
        // ones field by field.
        let custom = playbook.custom.as_ref().and_then(|c| c.get(loc.tag()));
        let deadline = alert
            .appeal_until()
            .map(|at| date_in(at, timezone))
            .unwrap_or_default();
        let values = [
            ("template", template.as_str()),
            ("from", from.as_str()),
            ("to", to.as_str()),
            ("waba", r.template.waba_id.as_str()),
            ("deadline", deadline.as_str()),
        ];
        let own = |text: Option<&String>| text.map(|x| fill(x, &values));
        let mut what = own(custom.and_then(|c| c.what.as_ref())).unwrap_or_else(|| {
            t(
                &format!("playbook-{}-what", playbook.variant.as_str()),
                base(),
            )
        });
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
        let steps = playbook
            .steps
            .iter()
            .map(|s| {
                let args = Args::new().str("deadline", deadline.clone());
                let own_step = custom.and_then(|c| c.steps.get(s.step.key()));
                RenderedStep {
                    text: own(own_step)
                        .unwrap_or_else(|| t(&format!("playbook-step-{}", s.step.as_str()), args)),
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
            why: own(custom.and_then(|c| c.why.as_ref())).unwrap_or_else(|| {
                t(
                    &format!("playbook-{}-why", playbook.variant.as_str()),
                    base(),
                )
            }),
            steps,
            labels: MessageLabels {
                what: t("alert-label-what", Args::new()),
                why: t("alert-label-why", Args::new()),
                next_steps: t("alert-label-next-steps", Args::new()),
                open_alert: t("alert-label-open", Args::new()),
                footer: t("alert-email-footer", Args::new()),
            },
        }
    }

    fn built_in(&self, variant: PlaybookVariant, locale: &str) -> LocaleTexts {
        let loc = Locale::from_tag(locale);
        // Placeholders stay as `{name}`, the syntax the editor uses.
        let args = || {
            ["template", "from", "to", "waba", "deadline"]
                .into_iter()
                .fold(Args::new(), |a, n| a.str(n, format!("{{{n}}}")))
        };
        let t = |key: String| self.catalog.render(loc, &key, &args());
        LocaleTexts {
            what: Some(t(format!("playbook-{}-what", variant.as_str()))),
            why: Some(t(format!("playbook-{}-why", variant.as_str()))),
            steps: variant
                .steps()
                .iter()
                .map(|s| {
                    (
                        s.key().to_owned(),
                        t(format!("playbook-step-{}", s.as_str())),
                    )
                })
                .collect(),
        }
    }
}

impl ChannelTexts for CatalogRenderer {
    fn test_message(&self, locale: &str, channel_name: &str) -> OutgoingMessage {
        let loc = Locale::from_tag(locale);
        let t = |key: &str, args: Args| self.catalog.render(loc, key, &args);
        OutgoingMessage {
            locale: loc.tag().to_owned(),
            title: t("channel-test-title", Args::new()),
            body: format!(
                "{}\n\n{}",
                t(
                    "channel-test-body",
                    Args::new().str("channel", channel_name.to_owned())
                ),
                t("channel-footer", Args::new())
            ),
            severity: Severity::Info,
            links: vec![MessageLink {
                label: t("channel-test-link", Args::new()),
                target: AppLink::Channels,
            }],
            event: MessageEvent::Test,
        }
    }

    fn channel_footer(&self, locale: &str) -> String {
        self.catalog
            .render(Locale::from_tag(locale), "channel-footer", &Args::new())
    }
}
