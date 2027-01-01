//! Alert and Playbook texts from the Fluent catalog (`infra-i18n`, keys
//! `alert-*` and `playbook-*` in `shared/modules/i18n/locales/*.ftl`).
//! Dates are `YYYY-MM-DD` in the Workspace time zone; Category names are
//! never translated.

use chrono::DateTime;
use chrono_tz::Tz;
use infra_i18n::{Args, Catalog, Locale};

use shared_entities::cost_impact::{CostImpact, CostImpactUnknown};
use shared_entities::phone_quality::QualityRating;

use crate::domain::entities::alert::Severity;
use crate::domain::entities::alert::{
    Alert, AlertFacts, AlertKind, BudgetFacts, FrequencyCapFacts, QualityFacts,
};
use crate::domain::entities::message::{
    AppLink, MessageEvent, MessageLabels, MessageLink, OutgoingMessage, RenderedAlert, RenderedStep,
};
use crate::domain::entities::playbook::{Playbook, PlaybookVariant};
use crate::domain::entities::playbook_content::{LocaleTexts, PLACEHOLDERS, fill};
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

/// Micros as a plain decimal (`21600000` -> `21.6`).
fn format_micros(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let m = micros.unsigned_abs();
    let frac = format!("{:06}", m % 1_000_000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{}", m / 1_000_000)
    } else {
        format!("{sign}{}.{frac}", m / 1_000_000)
    }
}

fn money(micros: i64, currency: &str) -> String {
    format!("{} {currency}", format_micros(micros))
}

/// Money in micros as a short amount string (`1234.50 USD`), without
/// locale grouping: Channel texts are plain text and every locale uses it.
pub fn money_in(micros: i64, currency: &str) -> String {
    money(micros, currency)
}

/// The cost impact sentence appended to the summary. The unknown copy says
/// which fact was missing (volume, or the Rate Card gap), never a guess.
fn cost_line(
    impact: Option<&CostImpact>,
    unknown: Option<CostImpactUnknown>,
    t: &dyn Fn(&str, Args) -> String,
) -> String {
    let Some(ci) = impact else {
        return match unknown {
            Some(CostImpactUnknown::Gap) => t("alert-cost-impact-gap-unknown", Args::new()),
            // `None`: Alerts saved before the reason was recorded.
            Some(CostImpactUnknown::Volume) | None => {
                t("alert-cost-impact-volume-unknown", Args::new())
            }
        };
    };
    let days = ci.period_days.to_string();
    let volume = ci.volume.to_string();
    if ci.is_exact() {
        t(
            "alert-cost-impact-exact",
            Args::new()
                .str("amount", money(ci.min_micros, &ci.currency))
                .str("days", days)
                .str("volume", volume)
                .str("gap", money(ci.gap_min_micros, &ci.currency)),
        )
    } else {
        t(
            "alert-cost-impact-range",
            Args::new()
                .str("min", money(ci.min_micros, &ci.currency))
                .str("max", money(ci.max_micros, &ci.currency))
                .str("days", days)
                .str("volume", volume)
                .str("gap_min", money(ci.gap_min_micros, &ci.currency))
                .str("gap_max", money(ci.gap_max_micros, &ci.currency)),
        )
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
            AlertFacts::Budget(b) => return self.render_budget(b, playbook, loc),
            AlertFacts::FrequencyCap(f) => {
                return self.render_frequency_cap(f, playbook, loc);
            }
        };
        let kind = match alert.kind {
            AlertKind::ReclassificationImpending => "impending",
            // Quality, Budget and Frequency-Cap Alerts carry their own facts.
            AlertKind::ReclassificationApplied
            | AlertKind::QualityDowngrade
            | AlertKind::BudgetWarning
            | AlertKind::BudgetExceeded
            | AlertKind::FrequencyCap => "applied",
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
        let summary = format!(
            "{} {}",
            t(&format!("alert-{kind}-summary"), base()),
            cost_line(
                r.cost_impact.as_ref(),
                r.cost_impact_unknown,
                &|key, args| t(key, args),
            )
        );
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
            summary,
            what,
            why: own(custom.and_then(|c| c.why.as_ref())).unwrap_or_else(|| {
                t(
                    &format!("playbook-{}-why", playbook.variant.as_str()),
                    base(),
                )
            }),
            steps,
            labels: self.labels(loc),
        }
    }

    fn built_in(&self, variant: PlaybookVariant, locale: &str) -> LocaleTexts {
        let loc = Locale::from_tag(locale);
        // Placeholders stay as `{name}`, the syntax the editor uses.
        let args = || {
            PLACEHOLDERS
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

    fn render_budget(&self, b: &BudgetFacts, playbook: &Playbook, loc: Locale) -> RenderedAlert {
        let t = |key: &str, args: Args| self.catalog.render(loc, key, &args);
        let scope = match (&b.scope, &b.waba_id) {
            (shared_entities::budget::BudgetScope::Waba, Some(waba)) => {
                t("budget-scope-waba", Args::new().str("waba", waba.clone()))
            }
            (shared_entities::budget::BudgetScope::Waba, None) => {
                t("budget-scope-workspace", Args::new())
            }
            (shared_entities::budget::BudgetScope::Workspace, _) => {
                t("budget-scope-workspace", Args::new())
            }
        };
        let budget = money_in(b.budget_micros, &b.budget_currency);
        let spent = money_in(b.spent_micros, &b.budget_currency);
        let percent = format!("{}%", b.threshold_percent);
        let date = b.local_date.clone();
        let base = || {
            Args::new()
                .str("scope", scope.clone())
                .str("budget", budget.clone())
                .str("spent", spent.clone())
                .str("percent", percent.clone())
                .str("date", date.clone())
        };
        let variant = playbook.variant.as_str();
        let custom = playbook.custom.as_ref().and_then(|c| c.get(loc.tag()));
        let values = [
            ("scope", scope.as_str()),
            ("budget", budget.as_str()),
            ("spent", spent.as_str()),
            ("percent", percent.as_str()),
            ("date", date.as_str()),
            ("waba", b.waba_id.as_deref().unwrap_or("")),
        ];
        let own = |text: Option<&String>| text.map(|x| fill(x, &values));
        let mut what = own(custom.and_then(|c| c.what.as_ref()))
            .unwrap_or_else(|| t(&format!("playbook-{variant}-what"), base()));
        if b.conversion_missing {
            what = format!("{what} {}", t("budget-conversion-missing", Args::new()));
        }
        let steps = playbook
            .steps
            .iter()
            .map(|s| {
                let args = base();
                RenderedStep {
                    text: own(custom.and_then(|c| c.steps.get(s.step.key())))
                        .unwrap_or_else(|| t(&format!("playbook-step-{}", s.step.as_str()), args)),
                    link: s.link.clone().map(|l| {
                        let label = t(&format!("playbook-link-{}", l.kind()), Args::new());
                        (l, label)
                    }),
                }
            })
            .collect();
        let kind = if b.threshold == shared_entities::budget::BudgetThresholdLevel::Exceeded {
            "exceeded"
        } else {
            "warning"
        };
        RenderedAlert {
            locale: loc.tag().to_owned(),
            title: t(&format!("alert-budget-{kind}-title"), base()),
            summary: t(&format!("alert-budget-{kind}-summary"), base()),
            what,
            why: own(custom.and_then(|c| c.why.as_ref()))
                .unwrap_or_else(|| t(&format!("playbook-{variant}-why"), base())),
            steps,
            labels: self.labels(loc),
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
        // Operator texts of this locale replace the built-in ones.
        let custom = playbook.custom.as_ref().and_then(|c| c.get(loc.tag()));
        let values = [
            ("phone", phone.as_str()),
            ("from", from.as_str()),
            ("to", to.as_str()),
            ("waba", q.phone.waba_id.as_str()),
        ];
        let own = |text: Option<&String>| text.map(|x| fill(x, &values));
        let mut what = own(custom.and_then(|c| c.what.as_ref()))
            .unwrap_or_else(|| t(&format!("playbook-{variant}-what"), base()));
        if q.first_seen {
            what = format!("{what} {}", t("playbook-quality-first-seen", Args::new()));
        }
        let steps = playbook
            .steps
            .iter()
            .map(|s| RenderedStep {
                text: own(custom.and_then(|c| c.steps.get(s.step.key()))).unwrap_or_else(|| {
                    t(&format!("playbook-step-{}", s.step.as_str()), Args::new())
                }),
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
            why: own(custom.and_then(|c| c.why.as_ref()))
                .unwrap_or_else(|| t(&format!("playbook-{variant}-why"), base())),
            steps,
            labels: self.labels(loc),
        }
    }
}

impl CatalogRenderer {
    fn render_frequency_cap(
        &self,
        f: &FrequencyCapFacts,
        playbook: &Playbook,
        loc: Locale,
    ) -> RenderedAlert {
        let t = |key: &str, args: Args| self.catalog.render(loc, key, &args);
        let count = f.count.max(0).to_string();
        let window = f.window_minutes.to_string();
        let base = || {
            Args::new()
                .str("waba", f.waba_id.clone())
                .str("count", count.clone())
                .str("window", window.clone())
        };
        let variant = playbook.variant.as_str();
        // Operator texts of this locale replace the built-in ones.
        let custom = playbook.custom.as_ref().and_then(|c| c.get(loc.tag()));
        let values = [
            ("waba", f.waba_id.as_str()),
            ("count", count.as_str()),
            ("window", window.as_str()),
        ];
        let own = |text: Option<&String>| text.map(|x| fill(x, &values));
        let steps = playbook
            .steps
            .iter()
            .map(|s| RenderedStep {
                text: own(custom.and_then(|c| c.steps.get(s.step.key()))).unwrap_or_else(|| {
                    t(&format!("playbook-step-{}", s.step.as_str()), Args::new())
                }),
                link: s.link.clone().map(|l| {
                    let label = t(&format!("playbook-link-{}", l.kind()), Args::new());
                    (l, label)
                }),
            })
            .collect();
        RenderedAlert {
            locale: loc.tag().to_owned(),
            title: t("alert-frequency-cap-title", base()),
            summary: t("alert-frequency-cap-summary", base()),
            what: own(custom.and_then(|c| c.what.as_ref()))
                .unwrap_or_else(|| t(&format!("playbook-{variant}-what"), base())),
            why: own(custom.and_then(|c| c.why.as_ref()))
                .unwrap_or_else(|| t(&format!("playbook-{variant}-why"), base())),
            steps,
            labels: self.labels(loc),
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
