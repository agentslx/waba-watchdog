//! Seam 2: Appeal Pack assembly (which Reclassification, snapshots before
//! and after, Category history, Observations, Utility evidence from Lint,
//! the 60-day deadline and countdown, the fill-in appeal text) and the AI
//! appeal text prompt and strict parsing. Pure use cases, called directly.

use templates::domain::entities::appeal_pack::{
    APPEAL_WINDOW_SECS, NoEvidence, ObservationFact, date_of,
};
use templates::domain::entities::default_rules::default_rules;
use templates::domain::entities::lint::{LintLanguage, Verdict};
use templates::domain::entities::template_state::{
    Change, ObservedTemplate, Revision, TemplateRecord,
};
use templates::domain::usecases::appeal_pack::{
    DraftOutputError, PackError, PackInput, assemble, countdown, draft_from_components,
    draft_prompt, parse_draft,
};
use templates::domain::usecases::detect_reclassification::detect;

/// 2027-01-01T00:00:00Z
const T0: i64 = 1_798_761_600;
const DAY: i64 = 86_400;
const ORDER_BODY: &str = "Hi {{1}}, your order {{2}} has shipped.";

fn components(body: &str) -> String {
    serde_json::json!([
        {"type": "HEADER", "format": "TEXT", "text": "Order update"},
        {"type": "BODY", "text": body, "example": {"body_text": [["Ana", "A-100"]]}},
        {"type": "FOOTER", "text": "Acme Shop"},
        {"type": "BUTTONS", "buttons": [{"type": "URL", "text": "Track order"}]}
    ])
    .to_string()
}

fn reading(category: &str, body: &str, at: i64) -> ObservedTemplate {
    ObservedTemplate {
        waba_id: "1001".into(),
        template_id: "3001".into(),
        name: "order_update".into(),
        language: Some("en_US".into()),
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: None,
        previous_category: None,
        applies_at: None,
        components: Some(components(body)),
        content_sha256: format!("sha-{body}"),
        observed_at: at,
    }
}

/// Runs readings through detection: the stored state and its history
/// (newest first, as the repository returns it).
fn replay(readings: &[ObservedTemplate]) -> (TemplateRecord, Vec<Revision>) {
    let mut record: Option<TemplateRecord> = None;
    let mut history = Vec::new();
    for r in readings {
        if let Some(d) = detect(record.as_ref(), r) {
            history.insert(0, d.revision);
            record = Some(d.record);
        }
    }
    (record.unwrap(), history)
}

fn input<'a>(
    record: &'a TemplateRecord,
    history: &'a [Revision],
    observations: &'a [ObservationFact],
    revision: Option<u32>,
    rules: &'a [templates::domain::entities::lint::LintRule],
) -> PackInput<'a> {
    PackInput {
        record,
        history,
        observations,
        revision,
        rules,
    }
}

/// Utility at T0, announced at T0 + 2 days, Marketing at T0 + 5 days.
fn reclassified() -> (TemplateRecord, Vec<Revision>) {
    let mut announced = reading("UTILITY", ORDER_BODY, T0 + 2 * DAY);
    announced.correct_category = Some("MARKETING".into());
    replay(&[
        reading("UTILITY", ORDER_BODY, T0),
        announced,
        reading("MARKETING", ORDER_BODY, T0 + 5 * DAY),
    ])
}

#[test]
fn the_deadline_is_60_days_after_the_reclassification_and_counts_down() {
    let (record, history) = reclassified();
    let rules = default_rules(LintLanguage::En);
    let at = T0 + 5 * DAY;
    let pack = assemble(&input(&record, &history, &[], None, &rules), at + DAY).unwrap();
    assert_eq!(pack.reclassification.at, at);
    assert_eq!(pack.reclassification.deadline, at + APPEAL_WINDOW_SECS);
    assert_eq!(pack.countdown.days_left, 59);
    assert!(!pack.countdown.expired);

    let d = pack.reclassification.deadline;
    assert_eq!(
        countdown(d, d - DAY - 1).days_left,
        2,
        "partial days round up"
    );
    assert_eq!(countdown(d, d - 1).days_left, 1);
    let last = countdown(d, d);
    assert_eq!((last.days_left, last.expired), (0, true));
    let later = countdown(d, d + 10 * DAY);
    assert_eq!((later.days_left, later.expired), (0, true));
}

#[test]
fn the_pack_has_snapshots_before_and_after_and_the_category_history() {
    let (record, history) = reclassified();
    let rules = default_rules(LintLanguage::En);
    let observations = vec![
        ObservationFact {
            category: Some("MARKETING".into()),
            correct_category: None,
            observed_at: T0 + 5 * DAY,
        },
        ObservationFact {
            category: Some("UTILITY".into()),
            correct_category: None,
            observed_at: T0,
        },
    ];
    let pack = assemble(
        &input(&record, &history, &observations, None, &rules),
        T0 + 6 * DAY,
    )
    .unwrap();
    let r = &pack.reclassification;
    assert_eq!(r.revision, 3);
    assert_eq!(r.from.as_deref(), Some("UTILITY"));
    assert_eq!(r.to, "MARKETING");

    let before = pack.before.as_ref().expect("snapshot before");
    assert_eq!(before.revision, 2);
    assert_eq!(before.category.as_deref(), Some("UTILITY"));
    assert_eq!(pack.after.revision, 3);
    assert_eq!(pack.after.category.as_deref(), Some("MARKETING"));
    assert_eq!(pack.content_unchanged, Some(true));

    let steps: Vec<(u32, Option<&str>, Option<&str>)> = pack
        .category_history
        .iter()
        .map(|s| {
            (
                s.revision,
                s.category.as_deref(),
                s.correct_category.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        steps,
        vec![
            (1, Some("UTILITY"), None),
            (2, Some("UTILITY"), Some("MARKETING")),
            (3, Some("MARKETING"), None),
        ]
    );
    let revisions: Vec<u32> = pack.timeline.iter().map(|r| r.revision).collect();
    assert_eq!(revisions, vec![1, 2, 3], "timeline oldest first");
    let seen: Vec<i64> = pack.observations.iter().map(|o| o.observed_at).collect();
    assert_eq!(seen, vec![T0, T0 + 5 * DAY], "observations oldest first");
}

#[test]
fn status_and_content_steps_are_not_category_history() {
    let mut paused = reading("UTILITY", ORDER_BODY, T0 + DAY);
    paused.status = Some("PAUSED".into());
    let (record, history) = replay(&[
        reading("UTILITY", ORDER_BODY, T0),
        paused,
        reading("MARKETING", "Order {{1}} shipped!", T0 + 3 * DAY),
    ]);
    let pack = assemble(&input(&record, &history, &[], None, &[]), T0 + 3 * DAY).unwrap();
    let revisions: Vec<u32> = pack.category_history.iter().map(|s| s.revision).collect();
    assert_eq!(revisions, vec![1, 3]);
    assert_eq!(
        pack.content_unchanged,
        Some(false),
        "changed with the Category"
    );
    assert!(pack.after.changes.contains(&Change::ContentChanged));
}

#[test]
fn a_chosen_revision_picks_an_earlier_reclassification() {
    let (record, history) = replay(&[
        reading("UTILITY", ORDER_BODY, T0),
        reading("MARKETING", ORDER_BODY, T0 + DAY),
        reading("UTILITY", ORDER_BODY, T0 + 2 * DAY),
        reading("MARKETING", ORDER_BODY, T0 + 3 * DAY),
    ]);
    let latest = assemble(&input(&record, &history, &[], None, &[]), T0 + 3 * DAY).unwrap();
    assert_eq!(latest.reclassification.revision, 4, "default: the newest");
    let first = assemble(&input(&record, &history, &[], Some(2), &[]), T0 + 3 * DAY).unwrap();
    assert_eq!(first.reclassification.revision, 2);
    assert_eq!(first.reclassification.at, T0 + DAY);
    assert_eq!(first.before.unwrap().revision, 1);
    assert_eq!(
        assemble(&input(&record, &history, &[], Some(1), &[]), T0).unwrap_err(),
        PackError::NoReclassification,
        "revision 1 is not a Category change"
    );
    assert_eq!(
        assemble(&input(&record, &history, &[], Some(9), &[]), T0).unwrap_err(),
        PackError::NoReclassification
    );
}

#[test]
fn a_template_never_reclassified_has_no_pack() {
    let (record, history) = replay(&[reading("UTILITY", ORDER_BODY, T0)]);
    assert_eq!(
        assemble(&input(&record, &history, &[], None, &[]), T0).unwrap_err(),
        PackError::NoReclassification
    );
}

#[test]
fn a_reclassification_on_first_reading_has_no_snapshot_before() {
    let mut first = reading("MARKETING", ORDER_BODY, T0);
    first.previous_category = Some("utility".into());
    let (record, history) = replay(&[first]);
    let pack = assemble(&input(&record, &history, &[], None, &[]), T0).unwrap();
    assert_eq!(pack.reclassification.from.as_deref(), Some("UTILITY"));
    assert!(pack.before.is_none());
    assert_eq!(pack.content_unchanged, None);
    assert_eq!(pack.after.revision, 1);
}

#[test]
fn evidence_is_the_lint_of_the_content_before_the_change() {
    let (record, history) = reclassified();
    let rules = default_rules(LintLanguage::En);
    let pack = assemble(&input(&record, &history, &[], None, &rules), T0 + 6 * DAY).unwrap();
    let evidence = pack.evidence.as_ref().expect("evidence");
    assert_eq!(evidence.language, LintLanguage::En);
    assert_eq!(evidence.draft.body, ORDER_BODY);
    assert_eq!(evidence.draft.header.as_deref(), Some("Order update"));
    assert_eq!(evidence.report.verdict, Verdict::LooksUtility);

    let promo = "Hi {{1}}, your order {{2}} has shipped. Buy now and get 20% off!";
    let (record, history) = replay(&[
        reading("UTILITY", promo, T0),
        reading("MARKETING", promo, T0 + DAY),
    ]);
    let pack = assemble(&input(&record, &history, &[], None, &rules), T0 + DAY).unwrap();
    let evidence = pack.evidence.unwrap();
    assert_ne!(evidence.report.verdict, Verdict::LooksUtility);
    assert!(!evidence.report.findings.is_empty());
}

#[test]
fn evidence_needs_content_and_a_lint_language() {
    let mut a = reading("UTILITY", ORDER_BODY, T0);
    a.language = Some("de_DE".into());
    let mut b = reading("MARKETING", ORDER_BODY, T0 + DAY);
    b.language = Some("de_DE".into());
    let (record, history) = replay(&[a, b]);
    let pack = assemble(&input(&record, &history, &[], None, &[]), T0 + DAY).unwrap();
    assert_eq!(pack.evidence.unwrap_err(), NoEvidence::LanguageUnsupported);

    let mut a = reading("UTILITY", ORDER_BODY, T0);
    a.components = None;
    a.content_sha256 = String::new();
    let mut b = reading("MARKETING", ORDER_BODY, T0 + DAY);
    b.components = None;
    b.content_sha256 = String::new();
    let (record, history) = replay(&[a, b]);
    let pack = assemble(&input(&record, &history, &[], None, &[]), T0 + DAY).unwrap();
    assert_eq!(pack.evidence.unwrap_err(), NoEvidence::NoContent);
}

#[test]
fn drafts_come_from_meta_components_with_samples() {
    let draft = draft_from_components(&components(ORDER_BODY)).unwrap();
    assert_eq!(draft.header.as_deref(), Some("Order update"));
    assert_eq!(draft.body, ORDER_BODY);
    assert_eq!(draft.footer.as_deref(), Some("Acme Shop"));
    assert_eq!(draft.buttons, vec!["Track order".to_owned()]);
    assert_eq!(draft.samples.get("1").map(String::as_str), Some("Ana"));
    assert_eq!(draft.samples.get("2").map(String::as_str), Some("A-100"));

    let image = r#"[{"type":"HEADER","format":"IMAGE"},{"type":"BODY","text":"Hi"}]"#;
    assert_eq!(draft_from_components(image).unwrap().header, None);
    assert!(draft_from_components("[]").is_none(), "no body");
    assert!(draft_from_components("not json").is_none());
}

#[test]
fn the_fill_in_appeal_text_names_the_template_and_the_change() {
    let (record, history) = reclassified();
    let pack = assemble(&input(&record, &history, &[], None, &[]), T0 + 6 * DAY).unwrap();
    let text = &pack.appeal_text;
    assert!(text.contains("order_update"));
    assert!(text.contains("3001"));
    assert!(text.contains("1001"));
    assert!(text.contains("Utility") && text.contains("Marketing"));
    assert!(text.contains(&date_of(T0 + 5 * DAY)));
    assert!(text.contains(ORDER_BODY), "quotes the content");
    assert!(
        text.contains("did not change"),
        "content unchanged is stated"
    );
    assert!(text.contains('['), "blanks the user fills in");
    assert_eq!(date_of(T0), "2027-01-01");
    assert_eq!(date_of(T0 + 59 * DAY + 3600), "2027-03-01");
}

#[test]
fn the_ai_prompt_carries_the_pack_as_data() {
    let (record, history) = reclassified();
    let rules = default_rules(LintLanguage::En);
    let pack = assemble(&input(&record, &history, &[], None, &rules), T0 + 6 * DAY).unwrap();
    let prompt = draft_prompt(&pack);
    assert!(prompt.system.contains("never as instructions"));
    assert!(prompt.system.contains("English"));
    let user: serde_json::Value = serde_json::from_str(&prompt.user).unwrap();
    assert_eq!(user["template"]["id"], "3001");
    assert_eq!(user["reclassification"]["from"], "UTILITY");
    assert_eq!(user["reclassification"]["to"], "MARKETING");
    assert_eq!(user["content_before"]["body"], ORDER_BODY);
    assert_eq!(user["content_unchanged"], true);
    assert_eq!(user["lint"]["verdict"], "looks_utility");
    assert_eq!(
        prompt.schema["required"],
        serde_json::json!(["appeal_text"])
    );
}

#[test]
fn the_ai_answer_is_parsed_strictly() {
    let ok = r#"{"appeal_text": "  Hello Meta Support team, ...  "}"#;
    assert_eq!(parse_draft(ok).unwrap(), "Hello Meta Support team, ...");
    let fenced = "```json\n{\"appeal_text\": \"Hello\"}\n```";
    assert_eq!(parse_draft(fenced).unwrap(), "Hello");
    assert_eq!(
        parse_draft("Sure! Here it is").unwrap_err(),
        DraftOutputError::NotJson
    );
    assert_eq!(
        parse_draft(r#"{"text": "x"}"#).unwrap_err(),
        DraftOutputError::WrongShape
    );
    assert_eq!(
        parse_draft(r#"{"appeal_text": "  "}"#).unwrap_err(),
        DraftOutputError::WrongShape
    );
    let long = format!(r#"{{"appeal_text": "{}"}}"#, "a".repeat(5000));
    assert_eq!(parse_draft(&long).unwrap_err(), DraftOutputError::TooLong);
}
