//! Seam 2: `template_category_update` webhook readings and poll readings
//! of the same Template go through one detection. Whichever source comes
//! first makes the revision and the signal; the other finds nothing new
//! (first writer wins, no double Alerts). A webhook reading never touches
//! status or content.

use shared_entities::observation::{
    Reclassification, TemplateCategoryUpdate, TemplateRef, TemplateState,
};
use shared_entities::reclassification::ReclassificationKind;
use templates::domain::entities::template_state::{
    Change, Detection, Flag, ObservedTemplate, TemplateRecord,
};
use templates::domain::usecases::detect_reclassification::detect;

const T0: i64 = 1_798_797_600;
const HOUR: i64 = 3600;

fn template(name: Option<&str>) -> TemplateRef {
    TemplateRef {
        waba_id: "1001".into(),
        template_id: "9007199254740993".into(),
        name: name.map(Into::into),
        language: Some("en_US".into()),
    }
}

fn poll(category: &str, correct: Option<&str>, at: i64) -> ObservedTemplate {
    ObservedTemplate::from_state(TemplateState {
        template: template(Some("order_update")),
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: correct.map(Into::into),
        previous_category: None,
        components: Some(r#"[{"type":"BODY","text":"Order {{1}} shipped"}]"#.into()),
        content_sha256: "aa".into(),
        observed_at: at,
    })
}

fn impending(current: &str, correct: &str, at: i64) -> ObservedTemplate {
    ObservedTemplate::from_category_update(TemplateCategoryUpdate {
        template: template(Some("order_update")),
        observed_at: at,
        reclassification: Reclassification::Impending {
            current_category: current.into(),
            correct_category: correct.into(),
            applies_at: Some(at + 24 * HOUR),
        },
    })
}

fn applied(previous: Option<&str>, new: &str, at: i64) -> ObservedTemplate {
    ObservedTemplate::from_category_update(TemplateCategoryUpdate {
        template: template(Some("order_update")),
        observed_at: at,
        reclassification: Reclassification::Applied {
            previous_category: previous.map(Into::into),
            new_category: new.into(),
        },
    })
}

/// Applies the reading like `record_template_state` does.
fn apply(state: &mut Option<TemplateRecord>, o: &ObservedTemplate) -> Option<Detection> {
    let d = detect(state.as_ref(), o)?;
    *state = Some(d.record.clone());
    Some(d)
}

fn known() -> Option<TemplateRecord> {
    let mut state = None;
    apply(&mut state, &poll("UTILITY", None, T0)).unwrap();
    state
}

#[test]
fn webhook_then_poll_is_one_impending_signal() {
    let mut state = known();
    let d = apply(&mut state, &impending("UTILITY", "MARKETING", T0 + HOUR)).unwrap();
    assert_eq!(d.signals.len(), 1);
    assert_eq!(d.signals[0].kind, ReclassificationKind::Impending);
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
    assert_eq!(d.signals[0].to, "MARKETING");
    assert_eq!(d.signals[0].applies_at, Some(T0 + 25 * HOUR));
    // Status and content are kept from the poll.
    let r = state.as_ref().unwrap();
    assert_eq!(r.status.as_deref(), Some("APPROVED"));
    assert_eq!(r.content_sha256, "aa");
    assert!(r.components.is_some());
    assert_eq!(r.flag(), Some(Flag::Impending));

    // The Safety Poll later reads the same fact: nothing new.
    assert!(
        apply(
            &mut state,
            &poll("UTILITY", Some("MARKETING"), T0 + 2 * HOUR)
        )
        .is_none()
    );
}

#[test]
fn poll_then_webhook_is_one_impending_signal() {
    let mut state = known();
    let d = apply(&mut state, &poll("UTILITY", Some("MARKETING"), T0 + HOUR)).unwrap();
    assert_eq!(d.signals.len(), 1);
    assert!(
        apply(
            &mut state,
            &impending("UTILITY", "MARKETING", T0 + 2 * HOUR)
        )
        .is_none()
    );
}

#[test]
fn applied_webhook_then_poll_is_one_applied_signal() {
    let mut state = known();
    apply(&mut state, &impending("UTILITY", "MARKETING", T0 + HOUR)).unwrap();
    let d = apply(
        &mut state,
        &applied(Some("UTILITY"), "MARKETING", T0 + 25 * HOUR),
    )
    .unwrap();
    assert_eq!(d.signals.len(), 1);
    assert_eq!(d.signals[0].kind, ReclassificationKind::Applied);
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
    assert_eq!(state.as_ref().unwrap().flag(), Some(Flag::Applied));
    assert!(apply(&mut state, &poll("MARKETING", None, T0 + 26 * HOUR)).is_none());
}

#[test]
fn poll_then_applied_webhook_is_one_applied_signal() {
    let mut state = known();
    let d = apply(&mut state, &poll("MARKETING", None, T0 + HOUR)).unwrap();
    assert_eq!(d.signals[0].kind, ReclassificationKind::Applied);
    assert!(
        apply(
            &mut state,
            &applied(Some("UTILITY"), "MARKETING", T0 + 2 * HOUR)
        )
        .is_none()
    );
}

#[test]
fn applied_webhook_without_previous_uses_the_stored_category() {
    let mut state = known();
    let d = apply(&mut state, &applied(None, "MARKETING", T0 + HOUR)).unwrap();
    assert_eq!(d.signals[0].kind, ReclassificationKind::Applied);
    assert_eq!(d.signals[0].from.as_deref(), Some("UTILITY"));
    assert!(d.revision.changes.contains(&Change::CategoryApplied));
}

#[test]
fn a_late_webhook_older_than_the_poll_is_ignored() {
    let mut state = known();
    apply(&mut state, &poll("MARKETING", None, T0 + 2 * HOUR)).unwrap();
    // Meta's delivery of an older fact arrives after the poll.
    assert!(apply(&mut state, &impending("UTILITY", "MARKETING", T0 + HOUR)).is_none());
    assert!(
        apply(
            &mut state,
            &applied(Some("UTILITY"), "MARKETING", T0 + HOUR)
        )
        .is_none()
    );
}

#[test]
fn a_webhook_for_an_unknown_template_is_a_first_reading() {
    let mut state = None;
    let d = apply(&mut state, &impending("UTILITY", "MARKETING", T0)).unwrap();
    assert!(d.first_seen);
    assert_eq!(d.signals[0].kind, ReclassificationKind::Impending);
    assert_eq!(d.record.name, "order_update");
    assert_eq!(d.record.status, None);
    // The first poll adds status and content without a second signal.
    let d = apply(&mut state, &poll("UTILITY", Some("MARKETING"), T0 + HOUR)).unwrap();
    assert!(d.signals.is_empty());
    assert!(d.revision.changes.contains(&Change::ContentChanged));
}

#[test]
fn a_webhook_without_a_name_keeps_the_stored_name() {
    let mut state = known();
    let mut o = impending("UTILITY", "MARKETING", T0 + HOUR);
    o.name = String::new();
    apply(&mut state, &o).unwrap();
    assert_eq!(state.unwrap().name, "order_update");

    let mut first = None;
    let d = apply(&mut first, &o).unwrap();
    assert_eq!(
        d.record.name, "9007199254740993",
        "Template id as last resort"
    );
}
