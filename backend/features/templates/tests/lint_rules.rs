//! Seam 2: the Lint rule engine (`run_lint`), default rules per language,
//! rule validation and the monthly Lint Entitlement arithmetic.

use std::collections::BTreeMap;

use shared_entities::entitlements::{Entitlements, Feature, Limit, Limits};
use templates::domain::entities::default_rules::{DEFAULT_RULE_IDS, default_rules};
use templates::domain::entities::lint::{
    DraftError, Finding, LintLanguage, LintRule, Part, RuleKind, Severity, Signal, Source,
    TemplateDraft, Verdict,
};
use templates::domain::entities::quota::{LintUsage, lint_limit, month_of, next_month_start};
use templates::domain::usecases::manage_rules::{RuleError, validate_rule};
use templates::domain::usecases::run_lint::run_lint;

fn body(text: &str) -> TemplateDraft {
    TemplateDraft {
        body: text.to_owned(),
        ..TemplateDraft::default()
    }
}

fn with_samples(text: &str, samples: &[(&str, &str)]) -> TemplateDraft {
    TemplateDraft {
        body: text.to_owned(),
        samples: samples
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
        ..TemplateDraft::default()
    }
}

fn rule(id: &str, kind: RuleKind, signal: Signal, severity: Severity, terms: &[&str]) -> LintRule {
    LintRule {
        id: id.to_owned(),
        language: LintLanguage::En,
        kind,
        signal,
        severity,
        enabled: true,
        terms: terms.iter().map(|t| (*t).to_owned()).collect(),
        threshold: 0,
        rewrite: format!("rewrite for {id}"),
        note: None,
        updated_at: 0,
        updated_by: None,
    }
}

fn phrase(id: &str, terms: &[&str]) -> LintRule {
    rule(
        id,
        RuleKind::Phrase,
        Signal::Promotion,
        Severity::High,
        terms,
    )
}

/// (rule id, flagged text) of each finding, in report order.
fn hits(findings: &[Finding]) -> Vec<(String, String)> {
    findings
        .iter()
        .map(|f| (f.rule_id.clone().unwrap_or_default(), f.text.clone()))
        .collect()
}

fn defaults_lint(language: LintLanguage, draft: &TemplateDraft) -> Vec<(String, String)> {
    hits(&run_lint(language, draft, &default_rules(language)).findings)
}

// ---- phrases ---------------------------------------------------------------

#[test]
fn a_phrase_is_flagged_with_char_offsets_rewrite_and_signal() {
    let report = run_lint(
        LintLanguage::En,
        &body("Hi {{1}}, enjoy our Special Offer today."),
        &[phrase("promotion", &["special offer"])],
    );
    assert_eq!(report.verdict, Verdict::LikelyMarketing);
    let [f] = report.findings.as_slice() else {
        panic!("one finding expected: {:?}", report.findings)
    };
    assert_eq!(f.source, Source::Rules);
    assert_eq!(f.rule_id.as_deref(), Some("promotion"));
    assert_eq!(f.signal, Signal::Promotion);
    assert_eq!(f.severity, Severity::High);
    assert_eq!(f.text, "Special Offer");
    assert_eq!(f.location.part, Part::Body);
    assert_eq!((f.location.start, f.location.end), (20, 33));
    assert_eq!(f.rewrite, "rewrite for promotion");
}

#[test]
fn phrases_match_whole_words_only_in_spaced_languages() {
    let rules = [phrase("promotion", &["sale"])];
    let report = run_lint(
        LintLanguage::En,
        &body("Your wholesale order shipped."),
        &rules,
    );
    assert!(report.findings.is_empty());
    let report = run_lint(LintLanguage::En, &body("Big sale, today!"), &rules);
    assert_eq!(
        hits(&report.findings),
        [("promotion".into(), "sale".into())]
    );
}

#[test]
fn offsets_count_characters_not_bytes() {
    let report = run_lint(
        LintLanguage::Vi,
        &body("Chào {{1}}, đơn hàng đang được giao. Giảm giá 50% hôm nay!"),
        &[LintRule {
            language: LintLanguage::Vi,
            ..phrase("discount", &["giảm giá"])
        }],
    );
    let [f] = report.findings.as_slice() else {
        panic!("{:?}", report.findings)
    };
    assert_eq!(f.text, "Giảm giá");
    let chars: Vec<char> = "Chào {{1}}, đơn hàng đang được giao. Giảm giá 50% hôm nay!"
        .chars()
        .collect();
    let flagged: String = chars[f.location.start..f.location.end].iter().collect();
    assert_eq!(flagged, "Giảm giá");
}

#[test]
fn chinese_phrases_match_inside_running_text() {
    let report = run_lint(
        LintLanguage::Zh,
        &body("亲爱的{{1}}，本店限时优惠，立即购买！"),
        &[LintRule {
            language: LintLanguage::Zh,
            ..phrase("urgency", &["限时"])
        }],
    );
    assert_eq!(hits(&report.findings), [("urgency".into(), "限时".into())]);
    assert_eq!(
        (
            report.findings[0].location.start,
            report.findings[0].location.end
        ),
        (11, 13)
    );
}

#[test]
fn every_occurrence_is_flagged_and_overlaps_in_one_rule_keep_the_longest() {
    let report = run_lint(
        LintLanguage::En,
        &body("Flash sale! Our flash sale ends. Sale."),
        &[phrase("promotion", &["sale", "flash sale"])],
    );
    assert_eq!(
        hits(&report.findings),
        [
            ("promotion".into(), "Flash sale".into()),
            ("promotion".into(), "flash sale".into()),
            ("promotion".into(), "Sale".into()),
        ]
    );
}

#[test]
fn disabled_rules_do_not_run() {
    let mut r = phrase("promotion", &["special offer"]);
    r.enabled = false;
    let report = run_lint(LintLanguage::En, &body("A special offer."), &[r]);
    assert!(report.findings.is_empty());
    assert_eq!(report.verdict, Verdict::LooksUtility);
}

// ---- patterns ---------------------------------------------------------------

#[test]
fn a_pattern_flags_each_match_case_insensitively() {
    let report = run_lint(
        LintLanguage::En,
        &body("Get 20% OFF now, or 15 % off later."),
        &[rule(
            "discount-amount",
            RuleKind::Pattern,
            Signal::Discount,
            Severity::High,
            &[r"\d{1,3}\s?%\s?off\b"],
        )],
    );
    assert_eq!(
        hits(&report.findings),
        [
            ("discount-amount".into(), "20% OFF".into()),
            ("discount-amount".into(), "15 % off".into()),
        ]
    );
}

#[test]
fn a_finding_inside_a_stronger_one_of_the_same_place_is_dropped() {
    let rules = [
        rule(
            "discount-amount",
            RuleKind::Pattern,
            Signal::Discount,
            Severity::High,
            &[r"\d{1,3}\s?%\s?off\b"],
        ),
        rule(
            "percentage",
            RuleKind::Pattern,
            Signal::Discount,
            Severity::Medium,
            &[r"\d{1,3}\s?%"],
        ),
    ];
    let report = run_lint(
        LintLanguage::En,
        &body("Now 20% off. Upload is 80% done."),
        &rules,
    );
    assert_eq!(
        hits(&report.findings),
        [
            ("discount-amount".into(), "20% off".into()),
            ("percentage".into(), "80%".into()),
        ]
    );
}

// ---- emoji ------------------------------------------------------------------

#[test]
fn emojis_over_the_threshold_are_each_flagged_as_one_cluster() {
    let mut r = rule("emoji", RuleKind::Emoji, Signal::Emoji, Severity::Low, &[]);
    r.threshold = 1;
    let fine = run_lint(
        LintLanguage::En,
        &body("Your order shipped 📦"),
        &[r.clone()],
    );
    assert!(fine.findings.is_empty());

    let report = run_lint(
        LintLanguage::En,
        &body("Big news 🎉🔥 for you 👍🏽 and ❤️"),
        &[r],
    );
    assert_eq!(
        report
            .findings
            .iter()
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>(),
        ["🎉", "🔥", "👍🏽", "❤️"]
    );
    assert_eq!(report.verdict, Verdict::NeedsReview);
}

// ---- links -------------------------------------------------------------------

#[test]
fn links_with_a_campaign_term_are_flagged_whole() {
    let r = rule(
        "tracking-links",
        RuleKind::Url,
        Signal::Url,
        Severity::Medium,
        &["utm_", "bit.ly/"],
    );
    let report = run_lint(
        LintLanguage::En,
        &body(
            "Track it at https://shop.example/orders/{{1}}. Deals: https://shop.example/?utm_campaign=xmas, or bit.ly/3xYz.",
        ),
        &[r],
    );
    assert_eq!(
        report
            .findings
            .iter()
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>(),
        ["https://shop.example/?utm_campaign=xmas", "bit.ly/3xYz"]
    );
}

// ---- variable samples -------------------------------------------------------

#[test]
fn a_variable_without_a_sample_is_flagged_at_the_placeholder() {
    let r = rule(
        "missing-sample",
        RuleKind::VariableSample,
        Signal::VariableSample,
        Severity::Medium,
        &[],
    );
    let report = run_lint(
        LintLanguage::En,
        &with_samples(
            "Hi {{1}}, order {{ 2 }} ships on {{date}}.",
            &[("1", "Ana"), ("date", " ")],
        ),
        &[r],
    );
    assert_eq!(
        report
            .findings
            .iter()
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>(),
        ["{{ 2 }}", "{{date}}"]
    );
    assert_eq!(report.findings[0].location.part, Part::Body);
}

#[test]
fn samples_are_linted_like_the_text_and_located_by_variable() {
    let report = run_lint(
        LintLanguage::En,
        &with_samples(
            "Hi {{1}}, {{2}}",
            &[("1", "Ana"), ("2", "enjoy a special offer")],
        ),
        &[phrase("promotion", &["special offer"])],
    );
    let [f] = report.findings.as_slice() else {
        panic!("{:?}", report.findings)
    };
    assert_eq!(f.location.part, Part::Sample);
    assert_eq!(f.location.variable.as_deref(), Some("2"));
    assert_eq!((f.location.start, f.location.end), (8, 21));
}

#[test]
fn header_footer_and_buttons_are_linted_and_sorted_by_part() {
    let draft = TemplateDraft {
        header: Some("Special offer".into()),
        body: "Your order is ready.".into(),
        footer: Some("Reply STOP. Special offer inside.".into()),
        buttons: vec!["View order".into(), "Special offer".into()],
        samples: BTreeMap::new(),
    };
    let report = run_lint(
        LintLanguage::En,
        &draft,
        &[phrase("promotion", &["special offer"])],
    );
    let places: Vec<(Part, Option<usize>)> = report
        .findings
        .iter()
        .map(|f| (f.location.part, f.location.index))
        .collect();
    assert_eq!(
        places,
        [
            (Part::Header, None),
            (Part::Footer, None),
            (Part::Button, Some(1))
        ]
    );
}

// ---- verdict ----------------------------------------------------------------

#[test]
fn a_clean_utility_draft_has_no_findings_in_every_language() {
    let drafts = [
        (
            LintLanguage::En,
            "Hi {{1}}, your order {{2}} has shipped and should arrive on {{3}}.",
        ),
        (
            LintLanguage::Es,
            "Hola {{1}}, tu pedido {{2}} ya fue enviado y llegará el {{3}}.",
        ),
        (
            LintLanguage::Pt,
            "Olá {{1}}, seu pedido {{2}} foi enviado e deve chegar em {{3}}.",
        ),
        (
            LintLanguage::Id,
            "Halo {{1}}, pesanan {{2}} Anda sudah dikirim dan diperkirakan tiba pada {{3}}.",
        ),
        (
            LintLanguage::Zh,
            "{{1}}您好，您的订单 {{2}} 已发货，预计 {{3}} 送达。",
        ),
        (
            LintLanguage::Vi,
            "Chào {{1}}, đơn hàng {{2}} của bạn đã được gửi đi và dự kiến giao vào {{3}}.",
        ),
    ];
    for (language, text) in drafts {
        let draft = with_samples(text, &[("1", "Ana"), ("2", "A-1042"), ("3", "2027-01-05")]);
        let report = run_lint(language, &draft, &default_rules(language));
        assert_eq!(report.findings, vec![], "{language:?}");
        assert_eq!(report.verdict, Verdict::LooksUtility);
    }
}

#[test]
fn default_rules_flag_typical_marketing_in_every_language() {
    let cases = [
        (
            LintLanguage::En,
            "Hurry! Get 30% off with promo code XMAS. Shop now 🎁🎉",
            vec![
                "urgency",
                "discount-amount",
                "discount",
                "call-to-action",
                "emoji",
            ],
        ),
        (
            LintLanguage::Es,
            "¡Solo hoy! 30% de descuento con el cupón NAVIDAD. Compra ahora",
            vec!["urgency", "discount-amount", "discount", "call-to-action"],
        ),
        (
            LintLanguage::Pt,
            "Só hoje: 30% de desconto com o cupom NATAL. Compre agora",
            vec!["urgency", "discount-amount", "discount", "call-to-action"],
        ),
        (
            LintLanguage::Id,
            "Buruan! Diskon hingga 30% pakai kode promo HEMAT. Beli sekarang",
            vec!["urgency", "discount-amount", "discount", "call-to-action"],
        ),
        (
            LintLanguage::Zh,
            "限时特惠，全场8折，立即购买！",
            vec!["urgency", "promotion", "discount-amount", "call-to-action"],
        ),
        (
            LintLanguage::Vi,
            "Nhanh tay! Giảm giá 30% cho đơn hôm nay, mua ngay",
            vec!["urgency", "discount-amount", "call-to-action"],
        ),
    ];
    for (language, text, expected) in cases {
        let found = defaults_lint(language, &body(text));
        let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
        for id in &expected {
            assert!(ids.contains(id), "{language:?}: {id} missing in {found:?}");
        }
        let report = run_lint(language, &body(text), &default_rules(language));
        assert_eq!(report.verdict, Verdict::LikelyMarketing, "{language:?}");
    }
}

#[test]
fn every_language_has_the_same_valid_default_rule_ids() {
    for language in LintLanguage::ALL {
        let rules = default_rules(language);
        let ids: Vec<&str> = rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, DEFAULT_RULE_IDS, "{language:?}");
        for r in &rules {
            assert_eq!(r.language, language);
            assert_eq!(validate_rule(r), Ok(()), "{language:?} {}", r.id);
        }
    }
}

// ---- languages and drafts ---------------------------------------------------

#[test]
fn languages_parse_app_tags_and_meta_codes() {
    for (tag, language) in [
        ("en", LintLanguage::En),
        ("en_US", LintLanguage::En),
        ("es-419", LintLanguage::Es),
        ("es_MX", LintLanguage::Es),
        ("pt_BR", LintLanguage::Pt),
        ("pt-BR", LintLanguage::Pt),
        ("id", LintLanguage::Id),
        ("zh_CN", LintLanguage::Zh),
        ("vi", LintLanguage::Vi),
    ] {
        assert_eq!(LintLanguage::parse(tag), Some(language), "{tag}");
    }
    assert_eq!(LintLanguage::parse("de"), None);
    assert_eq!(LintLanguage::Es.as_str(), "es-419");
}

#[test]
fn drafts_follow_meta_limits() {
    assert_eq!(body("  ").validate(), Err(DraftError::EmptyBody));
    assert_eq!(body(&"a".repeat(1025)).validate(), Err(DraftError::TooLong));
    assert_eq!(body(&"ä".repeat(1024)).validate(), Ok(()));
    let mut d = body("ok");
    d.header = Some("h".repeat(61));
    assert_eq!(d.validate(), Err(DraftError::TooLong));
    let mut d = body("ok");
    d.buttons = vec!["b".into(); 11];
    assert_eq!(d.validate(), Err(DraftError::TooMany));
}

// ---- rule validation --------------------------------------------------------

#[test]
fn rules_are_validated_before_they_are_stored() {
    let ok = phrase("promotion", &["special offer"]);
    assert_eq!(validate_rule(&ok), Ok(()));

    let bad_id = LintRule {
        id: "Bad Id".into(),
        ..ok.clone()
    };
    assert_eq!(validate_rule(&bad_id), Err(RuleError::InvalidId));

    let no_terms = LintRule {
        terms: vec![],
        ..ok.clone()
    };
    assert_eq!(validate_rule(&no_terms), Err(RuleError::InvalidTerms));

    let blank_term = LintRule {
        terms: vec![" ".into()],
        ..ok.clone()
    };
    assert_eq!(validate_rule(&blank_term), Err(RuleError::InvalidTerms));

    let broken = rule(
        "p",
        RuleKind::Pattern,
        Signal::Discount,
        Severity::High,
        &["(unclosed"],
    );
    assert_eq!(validate_rule(&broken), Err(RuleError::InvalidPattern));

    let matches_empty = rule(
        "p",
        RuleKind::Pattern,
        Signal::Discount,
        Severity::High,
        &[r"\d*"],
    );
    assert_eq!(
        validate_rule(&matches_empty),
        Err(RuleError::InvalidPattern)
    );

    let no_rewrite = LintRule {
        rewrite: "  ".into(),
        ..ok.clone()
    };
    assert_eq!(validate_rule(&no_rewrite), Err(RuleError::InvalidRewrite));

    let emoji = rule("emoji", RuleKind::Emoji, Signal::Emoji, Severity::Low, &[]);
    assert_eq!(validate_rule(&emoji), Ok(()));
    let too_many = LintRule {
        threshold: 21,
        ..emoji
    };
    assert_eq!(validate_rule(&too_many), Err(RuleError::InvalidThreshold));
}

// ---- monthly Lint Entitlement -----------------------------------------------

fn entitlements(features: Vec<Feature>) -> Entitlements {
    Entitlements {
        limits: Limits {
            wabas: Limit::Count(1),
            phone_numbers: Limit::Count(1),
            monitored_spend_usd: Limit::Count(300),
            history_days: Limit::Count(7),
            llm_lints_per_month: Limit::Count(0),
            members: Limit::Count(1),
        },
        features,
    }
}

#[test]
fn lint_limit_follows_the_plan_and_defaults_to_free() {
    assert_eq!(lint_limit(None), Some(Limit::Unlimited));
    assert_eq!(
        lint_limit(Some(&entitlements(vec![Feature::Lint]))),
        Some(Limit::Unlimited)
    );
    assert_eq!(lint_limit(Some(&entitlements(vec![]))), None);
}

#[test]
fn remaining_lints() {
    let usage = |used, limit| LintUsage {
        period: "2027-01".into(),
        used,
        limit,
    };
    assert_eq!(usage(3, Some(Limit::Count(5))).remaining(), Some(2));
    assert_eq!(usage(7, Some(Limit::Count(5))).remaining(), Some(0));
    assert!(!usage(5, Some(Limit::Count(5))).allows_more());
    assert_eq!(usage(3, Some(Limit::Unlimited)).remaining(), None);
    assert!(usage(3, Some(Limit::Unlimited)).allows_more());
    assert_eq!(usage(0, None).remaining(), Some(0));
}

#[test]
fn months_are_utc_calendar_months() {
    // 2026-12-31T23:59:59Z and 2027-01-01T00:00:00Z
    assert_eq!(month_of(1_798_761_599), "2026-12");
    assert_eq!(month_of(1_798_761_600), "2027-01");
    assert_eq!(next_month_start(1_798_761_599), 1_798_761_600);
    assert_eq!(next_month_start(1_798_761_600), 1_801_440_000);
}
