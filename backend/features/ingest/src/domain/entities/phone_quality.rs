//! Quality Rating state of one Phone Number (ticket 27). `ingest` owns it
//! (stored on the Phone Number row, `waba_phone_number`): it holds the
//! token, reads `quality_rating` hourly and when Meta pushes
//! `phone_number_quality_update`, and diffs each reading against the
//! stored state here. A downgrade or a recovery becomes a
//! `phone_quality.changed` signal for `alerts`.
//!
//! Rules ([`assess`]):
//! - The same reading again is nothing new (no write).
//! - Ratings rank RED < YELLOW < GREEN. `UNKNOWN` (and any value Meta adds)
//!   is stored but never ranked: the last known rating stays, so GREEN ->
//!   UNKNOWN -> YELLOW is a downgrade from GREEN.
//! - Lower than the last known rating = downgrade, higher = recovery.
//! - First assessment (revision 0: only connect wrote the rating): a
//!   change since connect counts as a change; otherwise a number already
//!   below GREEN is a `first_seen` downgrade (shown, not delivered).
//! - Every stored change gets the next revision: the signal's event id.

use shared_entities::phone_quality::{QualityChangeKind, QualityRating};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QualityState {
    /// Meta's raw value as last read (`UNKNOWN` kept as is).
    pub rating: Option<String>,
    /// The last known rating (kept through `UNKNOWN` readings).
    pub known: Option<QualityRating>,
    /// 0 = never assessed; +1 per stored change.
    pub revision: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualityChange {
    pub kind: QualityChangeKind,
    /// The last known rating before (`None`: none).
    pub from: Option<QualityRating>,
    pub to: QualityRating,
    pub first_seen: bool,
}

/// The state to store and the signal to publish, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessment {
    pub next: QualityState,
    pub change: Option<QualityChange>,
}

fn normalize(raw: &str) -> Option<String> {
    let v = raw.trim().to_ascii_uppercase();
    (!v.is_empty()).then_some(v)
}

fn compare(before: QualityRating, now: QualityRating) -> Option<QualityChangeKind> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match now.rank().cmp(&before.rank()) {
        Less => Some(QualityChangeKind::Downgrade),
        Greater => Some(QualityChangeKind::Recovery),
        Equal => None,
    }
}

/// Diffs one reading against the stored state. `None`: nothing to store.
pub fn assess(current: &QualityState, reading: Option<&str>) -> Option<Assessment> {
    let reading = normalize(reading?)?;
    let first = current.revision == 0;
    if !first && current.rating.as_deref().and_then(normalize).as_deref() == Some(&reading) {
        return None;
    }
    let read = QualityRating::parse(&reading);
    let change = read.and_then(|to| match current.known {
        Some(from) => compare(from, to).map(|kind| QualityChange {
            kind,
            from: Some(from),
            to,
            first_seen: false,
        }),
        None if to == QualityRating::Green => None,
        None => Some(QualityChange {
            kind: QualityChangeKind::Downgrade,
            from: None,
            to,
            first_seen: first,
        }),
    });
    // First assessment, unchanged since connect and already below GREEN:
    // the rating the user should know about.
    let change = match (change, read, first) {
        (None, Some(to), true) if to != QualityRating::Green => Some(QualityChange {
            kind: QualityChangeKind::Downgrade,
            from: None,
            to,
            first_seen: true,
        }),
        (c, _, _) => c,
    };
    Some(Assessment {
        next: QualityState {
            rating: Some(reading),
            known: read.or(current.known),
            revision: current.revision + 1,
        },
        change,
    })
}
