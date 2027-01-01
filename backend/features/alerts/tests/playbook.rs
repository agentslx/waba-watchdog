//! Seam 2: Playbook selection per Alert type, severity, appeal deadline,
//! and the rendered texts in every launch locale.

mod common;

use alerts::data::renderer::CatalogRenderer;
use alerts::domain::entities::alert::{Alert, Severity, alert_id};
use alerts::domain::entities::message::{AppLink, OutgoingMessage};
use alerts::domain::entities::playbook::{DeepLink, PlaybookVariant, Step, playbook_for};
use alerts::domain::repositories::AlertRenderer;
use common::*;
use infra_i18n::{Catalog, Locale};
use shared_entities::cost_impact::{CostImpact, VolumeSource};
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

fn alert(s: &ReclassificationDetected) -> Alert {
    Alert::from_reclassification(alert_id(T0, "abcdef0123456789"), &s.event_id(), s, T0)
}

fn steps(a: &Alert) -> Vec<Step> {
    playbook_for(a).steps.into_iter().map(|s| s.step).collect()
}

#[test]
fn impending_marketing_points_to_lint_before_it_applies() {
    let a = alert(&impending(3));
    let p = playbook_for(&a);
    assert_eq!(p.variant, PlaybookVariant::ImpendingMarketing);
    assert_eq!(
        steps(&a),
        vec![
            Step::LintWording,
            Step::SplitPromotion,
            Step::ReviewTemplate,
            Step::ExpectCost
        ]
    );
    assert_eq!(
        p.links(),
        vec![
            DeepLink::Lint {
                template_id: "3001".into()
            },
            DeepLink::TemplateDetail {
                template_id: "3001".into()
            },
        ]
    );
    assert_eq!(p.links()[0].path(), "/templates/lint/?template=3001");
    assert_eq!(p.links()[1].path(), "/templates/view/?id=3001");
    assert_eq!(a.severity(), Severity::Warning);
    assert_eq!(a.appeal_until(), None);
}

#[test]
fn applied_marketing_asks_to_appeal_and_rewrite() {
    let a = alert(&applied(4));
    assert_eq!(playbook_for(&a).variant, PlaybookVariant::AppliedMarketing);
    assert_eq!(
        steps(&a),
        vec![
            Step::ReviewTemplate,
            Step::Appeal,
            Step::ResubmitRewrite,
            Step::ExpectCost,
            Step::WatchFrequencyCap
        ]
    );
    assert_eq!(a.severity(), Severity::Critical);
    assert_eq!(a.appeal_until(), Some(T0 + 60 * 86_400));
    // The Appeal step opens the Appeal Pack of this revision (ticket 37).
    let p = playbook_for(&a);
    let appeal = p.steps.iter().find(|s| s.step == Step::Appeal).unwrap();
    assert_eq!(
        appeal.link,
        Some(DeepLink::AppealPack {
            template_id: "3001".into(),
            revision: 4
        })
    );
    assert_eq!(
        appeal.link.as_ref().unwrap().path(),
        "/templates/appeal/?id=3001&revision=4"
    );
}

#[test]
fn a_move_away_from_marketing_needs_no_urgent_action() {
    let a = alert(&signal(ReclassificationKind::Applied, "UTILITY", 4));
    assert_eq!(playbook_for(&a).variant, PlaybookVariant::AppliedOther);
    assert_eq!(steps(&a), vec![Step::ReviewTemplate, Step::ConfirmUse]);
    assert_eq!(a.severity(), Severity::Info);
    let b = alert(&signal(
        ReclassificationKind::Impending,
        "AUTHENTICATION",
        4,
    ));
    assert_eq!(playbook_for(&b).variant, PlaybookVariant::ImpendingOther);
}

#[test]
fn an_unexpected_template_id_gets_no_deep_link() {
    let mut s = impending(3);
    s.template_id = "../admin".into();
    let p = playbook_for(&alert(&s));
    assert!(p.links().is_empty());
    assert_eq!(p.steps.len(), 4);
}

#[test]
fn texts_render_in_every_locale_with_the_facts() {
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let mut s = impending(3);
    s.applies_at = Some(T0 + 86_400);
    s.cost_impact = Some(CostImpact {
        period_days: 30,
        volume: 1_000,
        volume_source: VolumeSource::Analytics,
        currency: "USD".into(),
        gap_min_micros: 21_600,
        gap_max_micros: 21_600,
        min_micros: 21_600_000,
        max_micros: 21_600_000,
        converted: false,
        rate_date: None,
    });
    let a = alert(&s);
    let p = playbook_for(&a);
    let mut titles = std::collections::BTreeSet::new();
    for locale in Locale::ALL {
        let r = renderer.render(&a, &p, locale.tag(), "Asia/Ho_Chi_Minh");
        assert_eq!(r.locale, locale.tag());
        for text in [&r.title, &r.summary, &r.what, &r.why] {
            assert!(!text.is_empty());
            assert!(
                !text.contains("playbook-"),
                "missing key in {locale:?}: {text}"
            );
            assert!(
                !text.contains("alert-"),
                "missing key in {locale:?}: {text}"
            );
        }
        assert!(r.title.contains("order_update"), "{locale:?}: {}", r.title);
        assert!(r.what.contains("Marketing"), "{locale:?}: {}", r.what);
        assert!(r.summary.contains("21.6 USD"), "{locale:?}: {}", r.summary);
        // Applies 2027-01-16 10:00 UTC = 17:00 in Ho Chi Minh City.
        assert!(r.what.contains("2027-01-16"), "{locale:?}: {}", r.what);
        assert_eq!(r.steps.len(), 4);
        assert!(r.steps.iter().all(|s| !s.text.contains("playbook-")));
        let labelled: Vec<_> = r.steps.iter().filter_map(|s| s.link.clone()).collect();
        assert_eq!(labelled.len(), 2);
        titles.insert(r.title.clone());
    }
    assert_eq!(titles.len(), 6, "every locale has its own title");
}

#[test]
fn an_applied_reclassification_without_a_previous_category_is_still_explained() {
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let mut s = applied(4);
    s.from_category = None;
    let a = alert(&s);
    let r = renderer.render(&a, &playbook_for(&a), "en", "UTC");
    assert!(r.what.contains("Marketing"));
    assert!(!r.what.contains("UTILITY"));
    // Appeal deadline in the steps.
    assert!(
        r.steps.iter().any(|s| s.text.contains("2027-03-16")),
        "{:?}",
        r.steps
    );
}

#[test]
fn the_message_links_the_alert_first_then_the_playbook_pages() {
    let renderer = CatalogRenderer::new(Catalog::embedded().unwrap());
    let a = alert(&impending(3));
    let r = renderer.render(&a, &playbook_for(&a), "vi", "UTC");
    let m = OutgoingMessage::compose(&a, &r);
    assert_eq!(m.locale, "vi");
    assert_eq!(m.title, r.title);
    assert!(m.body.contains(&r.what));
    assert!(m.body.contains(&format!("1. {}", r.steps[0].text)));
    let targets: Vec<AppLink> = m.links.iter().map(|l| l.target.clone()).collect();
    assert_eq!(
        targets,
        vec![
            AppLink::Alert {
                alert_id: a.id.clone()
            },
            AppLink::Page(DeepLink::Lint {
                template_id: "3001".into()
            }),
            AppLink::Page(DeepLink::TemplateDetail {
                template_id: "3001".into()
            }),
        ]
    );
}
