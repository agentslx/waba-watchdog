//! Seam 2: Quality Rating rules per Phone Number (`phone_quality::assess`):
//! which reading is a downgrade, a recovery or nothing new.

use ingest::domain::entities::phone_quality::{QualityState, assess};
use shared_entities::phone_quality::{QualityChangeKind, QualityRating};

use QualityChangeKind::{Downgrade, Recovery};
use QualityRating::{Green, Red, Yellow};

/// A state after `revision` assessments, last read `rating`.
fn state(rating: &str, known: Option<QualityRating>, revision: u32) -> QualityState {
    QualityState {
        rating: Some(rating.to_owned()),
        known,
        revision,
    }
}

/// Only discovery (connect) wrote the rating: never assessed.
fn discovered(rating: &str) -> QualityState {
    state(rating, QualityRating::parse(rating), 0)
}

fn change(
    s: &QualityState,
    reading: &str,
) -> Option<(
    QualityChangeKind,
    Option<QualityRating>,
    QualityRating,
    bool,
)> {
    assess(s, Some(reading))
        .expect("a change to store")
        .change
        .map(|c| (c.kind, c.from, c.to, c.first_seen))
}

#[test]
fn the_same_reading_again_changes_nothing() {
    assert!(assess(&state("GREEN", Some(Green), 3), Some("GREEN")).is_none());
    assert!(assess(&state("YELLOW", Some(Yellow), 1), Some("yellow")).is_none());
    assert!(assess(&state("UNKNOWN", Some(Green), 2), Some("UNKNOWN")).is_none());
}

#[test]
fn every_drop_is_a_downgrade() {
    let green = state("GREEN", Some(Green), 1);
    let yellow = state("YELLOW", Some(Yellow), 2);
    assert_eq!(
        change(&green, "YELLOW"),
        Some((Downgrade, Some(Green), Yellow, false))
    );
    assert_eq!(
        change(&yellow, "RED"),
        Some((Downgrade, Some(Yellow), Red, false))
    );
    assert_eq!(
        change(&green, "RED"),
        Some((Downgrade, Some(Green), Red, false))
    );
}

#[test]
fn every_rise_is_a_recovery() {
    let red = state("RED", Some(Red), 4);
    assert_eq!(
        change(&red, "YELLOW"),
        Some((Recovery, Some(Red), Yellow, false))
    );
    assert_eq!(
        change(&red, "GREEN"),
        Some((Recovery, Some(Red), Green, false))
    );
}

#[test]
fn a_stored_change_gets_the_next_revision_and_keeps_the_raw_reading() {
    let a = assess(&state("GREEN", Some(Green), 4), Some("YELLOW")).unwrap();
    assert_eq!(a.next.revision, 5);
    assert_eq!(a.next.rating.as_deref(), Some("YELLOW"));
    assert_eq!(a.next.known, Some(Yellow));
}

#[test]
fn unknown_is_stored_but_never_ranked() {
    // GREEN -> UNKNOWN: no signal; the last known rating stays GREEN.
    let a = assess(&state("GREEN", Some(Green), 1), Some("UNKNOWN")).unwrap();
    assert!(a.change.is_none());
    assert_eq!(a.next.known, Some(Green));
    assert_eq!(a.next.rating.as_deref(), Some("UNKNOWN"));
    // ... and a later YELLOW is a downgrade from that GREEN.
    assert_eq!(
        change(&a.next, "YELLOW"),
        Some((Downgrade, Some(Green), Yellow, false))
    );
    // A new value Meta adds is not a rating either.
    let b = assess(&state("YELLOW", Some(Yellow), 1), Some("FLAGGED_SOMEHOW")).unwrap();
    assert!(b.change.is_none());
}

#[test]
fn a_first_rating_below_green_after_unknown_is_a_downgrade() {
    let s = state("UNKNOWN", None, 2);
    assert_eq!(change(&s, "YELLOW"), Some((Downgrade, None, Yellow, false)));
    assert_eq!(change(&s, "GREEN"), None);
}

#[test]
fn the_first_assessment_of_a_bad_number_is_a_first_seen_downgrade() {
    assert_eq!(
        change(&discovered("YELLOW"), "YELLOW"),
        Some((Downgrade, None, Yellow, true))
    );
    assert_eq!(
        change(&discovered("RED"), "RED"),
        Some((Downgrade, None, Red, true))
    );
    // A number never read before (new under the WABA).
    let new = QualityState::default();
    assert_eq!(change(&new, "RED"), Some((Downgrade, None, Red, true)));
}

#[test]
fn the_first_assessment_of_a_green_number_is_stored_without_a_signal() {
    let a = assess(&discovered("GREEN"), Some("GREEN")).expect("marked as assessed");
    assert!(a.change.is_none());
    assert_eq!(a.next.revision, 1);
    // Unknown first: stored, no signal.
    let b = assess(&QualityState::default(), Some("UNKNOWN")).unwrap();
    assert!(b.change.is_none());
    assert_eq!(b.next.known, None);
}

#[test]
fn a_change_since_connect_is_a_real_change_on_the_first_assessment() {
    assert_eq!(
        change(&discovered("GREEN"), "YELLOW"),
        Some((Downgrade, Some(Green), Yellow, false))
    );
    assert_eq!(
        change(&discovered("RED"), "GREEN"),
        Some((Recovery, Some(Red), Green, false))
    );
}

#[test]
fn a_missing_reading_changes_nothing() {
    assert!(assess(&state("GREEN", Some(Green), 1), None).is_none());
}
