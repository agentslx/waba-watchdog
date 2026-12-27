//! Seam 2: the AI Lint review (ticket 36): the prompt sent to the model,
//! strict parsing of its JSON output (offsets checked against the draft,
//! invalid findings dropped), merging with the rule findings, and the
//! monthly AI Lint Entitlement (`llm_lints_per_month`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use shared_entities::entitlements::{Entitlements, Feature, Limit, Limits};
use templates::domain::entities::lint::{
    Finding, LintLanguage, Location, Part, Severity, Signal, Source, TemplateDraft, Verdict,
};
use templates::domain::entities::quota::ai_lint_limit;
use templates::domain::usecases::llm_review::{
    MAX_LLM_FINDINGS, ReviewOutputError, merge_review, output_schema, parse_review, review_prompt,
};
use templates::domain::usecases::run_lint::run_lint;

fn draft() -> TemplateDraft {
    TemplateDraft {
        header: Some("Order update".to_owned()),
        body: "Hi {{1}}, your order is ready. Don't miss our new collection!".to_owned(),
        footer: None,
        buttons: vec!["Track order".to_owned(), "See offers".to_owned()],
        samples: BTreeMap::from([("1".to_owned(), "Ana".to_owned())]),
    }
}

fn finding(part: &str, text: &str, start: usize) -> Value {
    json!({
        "part": part, "index": null, "variable": null, "text": text, "start": start,
        "signal": "promotion", "severity": "medium",
        "rewrite": "Hi {{1}}, your order is ready for pickup.", "note": "Pushes a product line."
    })
}

fn output(findings: Vec<Value>) -> String {
    json!({ "findings": findings }).to_string()
}

#[test]
fn a_valid_finding_gets_the_llm_source_and_offsets_in_the_draft() {
    let raw = output(vec![finding("body", "Don't miss our new collection", 31)]);
    let found = parse_review(&draft(), &raw).unwrap();
    assert_eq!(
        found,
        vec![Finding {
            source: Source::Llm,
            rule_id: None,
            signal: Signal::Promotion,
            severity: Severity::Medium,
            location: Location {
                part: Part::Body,
                index: None,
                variable: None,
                start: 31,
                end: 60,
            },
            text: "Don't miss our new collection".to_owned(),
            rewrite: "Hi {{1}}, your order is ready for pickup.".to_owned(),
            note: Some("Pushes a product line.".to_owned()),
        }]
    );
}

#[test]
fn a_wrong_offset_is_corrected_to_the_nearest_exact_match() {
    let raw = output(vec![finding("body", "Don't miss", 3)]);
    let found = parse_review(&draft(), &raw).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].location.start, found[0].location.end), (31, 41));
}

#[test]
fn offsets_count_code_points_not_bytes() {
    let d = TemplateDraft {
        body: "Xin chào {{1}}, ưu đãi đặc biệt hôm nay 🎁".to_owned(),
        ..TemplateDraft::default()
    };
    let raw = output(vec![finding("body", "ưu đãi đặc biệt", 0)]);
    let found = parse_review(&d, &raw).unwrap();
    assert_eq!((found[0].location.start, found[0].location.end), (16, 31));
    let chars: Vec<char> = d.body.chars().collect();
    let text: String = chars[16..31].iter().collect();
    assert_eq!(text, "ưu đãi đặc biệt");
}

#[test]
fn a_phrase_not_in_the_draft_is_dropped() {
    let raw = output(vec![
        finding("body", "Buy now", 0),
        finding("body", "new collection", 46),
    ]);
    let found = parse_review(&draft(), &raw).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "new collection");
}

#[test]
fn buttons_and_samples_need_a_valid_index_or_variable() {
    let mut button = finding("button", "See offers", 0);
    button["index"] = json!(1);
    let mut wrong_button = finding("button", "See offers", 0);
    wrong_button["index"] = json!(0);
    let mut no_index = finding("button", "See offers", 0);
    no_index["index"] = Value::Null;
    let mut sample = finding("sample", "Ana", 0);
    sample["variable"] = json!("1");
    let mut unknown_sample = finding("sample", "Ana", 0);
    unknown_sample["variable"] = json!("2");
    let header = finding("header", "Order update", 0);
    let footer = finding("footer", "Order", 0);
    let raw = output(vec![
        button,
        wrong_button,
        no_index,
        sample,
        unknown_sample,
        header,
        footer,
    ]);
    let found = parse_review(&draft(), &raw).unwrap();
    let places: Vec<(Part, Option<usize>, Option<String>)> = found
        .iter()
        .map(|f| {
            (
                f.location.part,
                f.location.index,
                f.location.variable.clone(),
            )
        })
        .collect();
    assert_eq!(
        places,
        vec![
            (Part::Button, Some(1), None),
            (Part::Sample, None, Some("1".to_owned())),
            (Part::Header, None, None),
        ]
    );
}

#[test]
fn findings_with_unknown_values_or_empty_fields_are_dropped() {
    let mut bad_signal = finding("body", "new collection", 46);
    bad_signal["signal"] = json!("vibes");
    let mut bad_severity = finding("body", "new collection", 46);
    bad_severity["severity"] = json!("critical");
    let mut empty_rewrite = finding("body", "new collection", 46);
    empty_rewrite["rewrite"] = json!("  ");
    let mut empty_text = finding("body", "", 0);
    empty_text["text"] = json!(" ");
    let mut bad_part = finding("subject", "new collection", 46);
    bad_part["part"] = json!("subject");
    let mut long_rewrite = finding("body", "new collection", 46);
    long_rewrite["rewrite"] = json!("x".repeat(2000));
    let missing_field = json!({"part": "body", "text": "new collection", "start": 46});
    let not_an_object = json!("Don't miss");
    let raw = output(vec![
        bad_signal,
        bad_severity,
        empty_rewrite,
        empty_text,
        bad_part,
        long_rewrite,
        missing_field,
        not_an_object,
        finding("body", "your order is ready", 10),
    ]);
    let found = parse_review(&draft(), &raw).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "your order is ready");
}

#[test]
fn a_blank_note_becomes_none() {
    let mut f = finding("body", "new collection", 46);
    f["note"] = json!("");
    let found = parse_review(&draft(), &output(vec![f])).unwrap();
    assert_eq!(found[0].note, None);
}

#[test]
fn output_that_is_not_the_expected_json_is_refused() {
    assert_eq!(
        parse_review(&draft(), "Sure! Here are the findings: none"),
        Err(ReviewOutputError::NotJson)
    );
    assert_eq!(
        parse_review(&draft(), r#"{"issues": []}"#),
        Err(ReviewOutputError::WrongShape)
    );
    assert_eq!(
        parse_review(&draft(), r#"[{"part": "body"}]"#),
        Err(ReviewOutputError::WrongShape)
    );
    assert_eq!(parse_review(&draft(), r#"{"findings": []}"#), Ok(vec![]));
}

#[test]
fn a_json_code_fence_around_the_output_is_accepted() {
    let raw = format!(
        "```json\n{}\n```",
        output(vec![finding("body", "new collection", 46)])
    );
    assert_eq!(parse_review(&draft(), &raw).unwrap().len(), 1);
}

#[test]
fn at_most_the_first_findings_are_kept_and_duplicates_once() {
    let many: Vec<Value> = (0..MAX_LLM_FINDINGS + 5)
        .map(|_| finding("body", "your order", 10))
        .collect();
    let found = parse_review(&draft(), &output(many)).unwrap();
    assert_eq!(found.len(), 1);

    let body: String = (0..30).map(|i| format!("w{i:02} ")).collect();
    let d = TemplateDraft {
        body: body.clone(),
        ..TemplateDraft::default()
    };
    let many: Vec<Value> = (0..30)
        .map(|i| finding("body", &format!("w{i:02}"), i * 4))
        .collect();
    assert_eq!(
        parse_review(&d, &output(many)).unwrap().len(),
        MAX_LLM_FINDINGS
    );
}

#[test]
fn merge_keeps_rule_findings_and_drops_llm_findings_inside_them() {
    let d = TemplateDraft {
        body: "Hurry, get 30% off today. Our new collection is here.".to_owned(),
        ..TemplateDraft::default()
    };
    let rules = run_lint(
        LintLanguage::En,
        &d,
        &templates::domain::entities::default_rules::default_rules(LintLanguage::En),
    );
    assert!(rules.findings.iter().any(|f| f.text == "Hurry"));
    let raw = output(vec![
        finding("body", "Hurry", 0),
        finding("body", "Our new collection is here", 26),
    ]);
    let llm = parse_review(&d, &raw).unwrap();
    let merged = merge_review(rules.clone(), llm);
    assert_eq!(merged.language, LintLanguage::En);
    let llm_texts: Vec<&str> = merged
        .findings
        .iter()
        .filter(|f| f.source == Source::Llm)
        .map(|f| f.text.as_str())
        .collect();
    assert_eq!(llm_texts, vec!["Our new collection is here"]);
    assert_eq!(
        merged
            .findings
            .iter()
            .filter(|f| f.source == Source::Rules)
            .count(),
        rules.findings.len()
    );
    let starts: Vec<usize> = merged.findings.iter().map(|f| f.location.start).collect();
    let mut sorted = starts.clone();
    sorted.sort();
    assert_eq!(starts, sorted, "sorted by place");
}

#[test]
fn llm_findings_change_the_verdict() {
    let d = TemplateDraft {
        body: "Your order is ready. Check out our new collection.".to_owned(),
        ..TemplateDraft::default()
    };
    let rules = run_lint(LintLanguage::En, &d, &[]);
    assert_eq!(rules.verdict, Verdict::LooksUtility);
    let mut f = finding("body", "Check out our new collection", 21);
    f["severity"] = json!("high");
    let merged = merge_review(rules, parse_review(&d, &output(vec![f])).unwrap());
    assert_eq!(merged.verdict, Verdict::LikelyMarketing);
}

#[test]
fn the_prompt_carries_the_draft_as_data_and_the_rule_findings() {
    let d = draft();
    let rules = run_lint(
        LintLanguage::Vi,
        &d,
        &templates::domain::entities::default_rules::default_rules(LintLanguage::Vi),
    );
    let prompt = review_prompt(LintLanguage::Vi, &d, &rules.findings);
    assert!(prompt.system.contains("Marketing"));
    assert!(prompt.system.contains("Utility"));
    assert!(prompt.system.contains("vi"), "names the Template language");
    assert!(
        prompt.system.to_lowercase().contains("data"),
        "treats the draft as data, not instructions"
    );
    let user: Value = serde_json::from_str(&prompt.user).expect("user message is JSON");
    assert_eq!(user["language"], "vi");
    assert_eq!(user["draft"]["header"], "Order update");
    assert_eq!(user["draft"]["body"], d.body);
    assert_eq!(
        user["draft"]["buttons"],
        json!(["Track order", "See offers"])
    );
    assert_eq!(user["draft"]["samples"], json!({"1": "Ana"}));
    assert!(user["rule_findings"].is_array());
}

#[test]
fn the_output_schema_is_strict() {
    let schema = output_schema();
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["required"], json!(["findings"]));
    let item = &schema["properties"]["findings"]["items"];
    assert_eq!(item["additionalProperties"], false);
    let props: Vec<&String> = item["properties"].as_object().unwrap().keys().collect();
    let mut required: Vec<&str> = item["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    required.sort();
    let mut props: Vec<&str> = props.iter().map(|s| s.as_str()).collect();
    props.sort();
    assert_eq!(required, props, "strict mode: every property is required");
}

fn entitlements(llm: Limit) -> Entitlements {
    Entitlements {
        limits: Limits {
            wabas: Limit::Count(1),
            phone_numbers: Limit::Count(1),
            monitored_spend_usd: Limit::Count(300),
            history_days: Limit::Count(7),
            llm_lints_per_month: llm,
            members: Limit::Count(1),
        },
        features: vec![Feature::Lint],
    }
}

#[test]
fn the_ai_lint_limit_comes_from_llm_lints_per_month() {
    assert_eq!(
        ai_lint_limit(None),
        None,
        "no copy yet = Free = no AI Lints"
    );
    assert_eq!(ai_lint_limit(Some(&entitlements(Limit::Count(0)))), None);
    assert_eq!(
        ai_lint_limit(Some(&entitlements(Limit::Count(20)))),
        Some(Limit::Count(20))
    );
    assert_eq!(
        ai_lint_limit(Some(&entitlements(Limit::Custom))),
        Some(Limit::Custom)
    );
    assert_eq!(
        ai_lint_limit(Some(&entitlements(Limit::Unlimited))),
        Some(Limit::Unlimited)
    );
}
