//! Seam 2: Reclassification detection (Impending vs Applied, Applied
//! without a previous Category, first reading, content and status
//! snapshots, stale readings), calling the pure use case directly.

use shared_entities::reclassification::ReclassificationKind;
use templates::domain::entities::template_state::{
    Change, Flag, ObservedTemplate, Signal, TemplateRecord,
};
use templates::domain::usecases::detect_reclassification::detect;

const T0: i64 = 1_798_797_600;
const DAY: i64 = 86_400;

fn reading(category: &str, correct: Option<&str>, at: i64) -> ObservedTemplate {
    ObservedTemplate {
        waba_id: "1001".into(),
        template_id: "3001".into(),
        name: "order_update".into(),
        language: Some("en_US".into()),
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: correct.map(Into::into),
        previous_category: None,
        applies_at: None,
        components: Some(r#"[{"type":"BODY","text":"Order {{1}} shipped"}]"#.into()),
        content_sha256: "aa".into(),
        observed_at: at,
    }
}

/// The stored state after a first reading.
fn stored(category: &str, correct: Option<&str>) -> TemplateRecord {
    detect(None, &reading(category, correct, T0))
        .expect("first reading is new")
        .record
}

fn kinds(signals: &[Signal]) -> Vec<ReclassificationKind> {
    signals.iter().map(|s| s.kind).collect()
}

#[test]
fn first_reading_is_stored_without_signal_when_nothing_is_flagged() {
    let d = detect(None, &reading("UTILITY", None, T0)).unwrap();
    assert!(d.first_seen);
    assert!(d.signals.is_empty());
    assert_eq!(d.revision.revision, 1);
    assert_eq!(d.revision.changes, vec![Change::FirstSeen]);
    assert_eq!(d.record.category.as_deref(), Some("UTILITY"));
    assert_eq!(d.record.first_seen_at, T0);
    assert_eq!(d.record.flag(), None);
    assert!(
        d.revision
            .components
            .as_deref()
            .unwrap()
            .contains("shipped")
    );
}

#[test]
fn correct_category_on_first_reading_is_impending() {
    let d = detect(None, &reading("utility", Some("marketing"), T0)).unwrap();
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Impending]);
    let s = &d.signals[0];
    assert_eq!(s.from.as_deref(), Some("UTILITY"), "normalized");
    assert_eq!(s.to, "MARKETING");
    assert_eq!(d.record.flag(), Some(Flag::Impending));
    assert_eq!(d.record.impending_since, Some(T0));
    assert_eq!(
        d.revision.changes,
        vec![Change::FirstSeen, Change::Impending]
    );
}

#[test]
fn correct_category_equal_to_category_is_not_impending() {
    let d = detect(None, &reading("UTILITY", Some("UTILITY"), T0)).unwrap();
    assert!(d.signals.is_empty());
    assert_eq!(d.record.correct_category, None);
}

#[test]
fn previous_category_on_first_reading_is_applied() {
    let mut r = reading("MARKETING", None, T0);
    r.previous_category = Some("UTILITY".into());
    let d = detect(None, &r).unwrap();
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Applied]);
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
    assert_eq!(d.signals[0].to, "MARKETING");
    assert_eq!(d.record.flag(), Some(Flag::Applied));
}

#[test]
fn same_state_again_is_nothing_new() {
    let current = stored("UTILITY", None);
    assert_eq!(
        detect(Some(&current), &reading("UTILITY", None, T0 + DAY)),
        None
    );
    let impending = stored("UTILITY", Some("MARKETING"));
    assert_eq!(
        detect(
            Some(&impending),
            &reading("UTILITY", Some("MARKETING"), T0 + DAY)
        ),
        None,
        "an Impending Reclassification is announced once"
    );
}

#[test]
fn new_correct_category_is_impending() {
    let current = stored("UTILITY", None);
    let d = detect(
        Some(&current),
        &reading("UTILITY", Some("MARKETING"), T0 + DAY),
    )
    .unwrap();
    assert!(!d.first_seen);
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Impending]);
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
    assert_eq!(d.revision.revision, 2);
    assert_eq!(d.revision.changes, vec![Change::Impending]);
    assert_eq!(d.record.impending_since, Some(T0 + DAY));
}

#[test]
fn category_change_is_applied_with_the_stored_category_when_meta_omits_it() {
    let current = stored("UTILITY", Some("MARKETING"));
    let d = detect(Some(&current), &reading("MARKETING", None, T0 + DAY)).unwrap();
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Applied]);
    let s = &d.signals[0];
    assert_eq!(s.from.as_deref(), Some("UTILITY"), "diff with stored state");
    assert_eq!(s.to, "MARKETING");
    assert_eq!(d.revision.changes, vec![Change::CategoryApplied]);
    assert_eq!(d.revision.previous_category.as_deref(), Some("UTILITY"));
    assert_eq!(d.record.flag(), Some(Flag::Applied));
    assert_eq!(d.record.impending_since, None);
    let applied = d.record.applied.unwrap();
    assert_eq!(
        (applied.from.as_deref(), applied.to.as_str(), applied.at),
        (Some("UTILITY"), "MARKETING", T0 + DAY)
    );
}

#[test]
fn meta_previous_category_wins_when_given() {
    let current = stored("AUTHENTICATION", None);
    let mut r = reading("MARKETING", None, T0 + DAY);
    r.previous_category = Some("UTILITY".into());
    let d = detect(Some(&current), &r).unwrap();
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
}

#[test]
fn applied_without_any_known_previous_category_is_not_guessed() {
    let mut current = stored("UTILITY", None);
    current.category = None;
    let d = detect(Some(&current), &reading("MARKETING", None, T0 + DAY)).unwrap();
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Applied]);
    assert_eq!(d.signals[0].from, None);
}

#[test]
fn applied_and_a_new_impending_at_once_give_both_signals() {
    let current = stored("UTILITY", None);
    let d = detect(
        Some(&current),
        &reading("MARKETING", Some("UTILITY"), T0 + DAY),
    )
    .unwrap();
    assert_eq!(
        kinds(&d.signals),
        vec![
            ReclassificationKind::Applied,
            ReclassificationKind::Impending
        ]
    );
    assert_eq!(d.record.flag(), Some(Flag::Impending));
}

#[test]
fn impending_withdrawn_is_recorded_without_signal() {
    let current = stored("UTILITY", Some("MARKETING"));
    let d = detect(Some(&current), &reading("UTILITY", None, T0 + DAY)).unwrap();
    assert!(d.signals.is_empty());
    assert_eq!(d.revision.changes, vec![Change::ImpendingCleared]);
    assert_eq!(d.record.flag(), None);
}

#[test]
fn content_or_status_change_is_a_snapshot_without_signal() {
    let current = stored("UTILITY", None);
    let mut r = reading("UTILITY", None, T0 + DAY);
    r.content_sha256 = "bb".into();
    r.components = Some(r#"[{"type":"BODY","text":"Order {{1}} is on its way"}]"#.into());
    r.status = Some("PAUSED".into());
    let d = detect(Some(&current), &r).unwrap();
    assert!(d.signals.is_empty());
    assert_eq!(
        d.revision.changes,
        vec![Change::StatusChanged, Change::ContentChanged]
    );
    assert!(
        d.revision
            .components
            .as_deref()
            .unwrap()
            .contains("on its way")
    );
}

#[test]
fn reading_without_content_keeps_the_stored_content() {
    let current = stored("UTILITY", None);
    let mut r = reading("UTILITY", Some("MARKETING"), T0 + DAY);
    r.components = None;
    r.content_sha256 = String::new();
    let d = detect(Some(&current), &r).unwrap();
    assert_eq!(d.revision.changes, vec![Change::Impending]);
    assert_eq!(d.record.components, current.components);
    assert_eq!(d.record.content_sha256, current.content_sha256);
}

#[test]
fn older_reading_than_the_stored_one_is_ignored() {
    let current = detect(
        Some(&stored("UTILITY", None)),
        &reading("MARKETING", None, T0 + DAY),
    )
    .unwrap()
    .record;
    assert_eq!(
        detect(Some(&current), &reading("UTILITY", None, T0 + 1)),
        None
    );
}

#[test]
fn back_to_an_earlier_category_is_applied_again() {
    let marketing = detect(
        Some(&stored("UTILITY", None)),
        &reading("MARKETING", None, T0 + DAY),
    )
    .unwrap()
    .record;
    let d = detect(Some(&marketing), &reading("UTILITY", None, T0 + 2 * DAY)).unwrap();
    assert_eq!(kinds(&d.signals), vec![ReclassificationKind::Applied]);
    assert_eq!(d.signals[0].from.as_deref(), Some("MARKETING"));
    assert_eq!(d.revision.revision, 3);
}
