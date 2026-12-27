//! Reclassification detection: diff one Template reading against the
//! stored state. Pure (Seam 2: `tests/reclassification_detection.rs`).
//!
//! - Impending: `correct_category` set and different from the Category,
//!   announced once per (Category, `correct_category`) pair.
//! - Applied: the Category changed. The Category before is Meta's
//!   `previous_category` when given, else the stored one ("diff with stored
//!   state"); unknown stays `None`, never guessed. On a first reading,
//!   Meta's `previous_category` alone tells of an earlier change.
//! - Status and content changes make a new revision (snapshot) without a
//!   signal. A reading older than the stored one is ignored (out of order).
//! - Webhook and poll readings are diffed the same way: whichever arrives
//!   first makes the revision and the signal, the other finds nothing new
//!   (no double Alerts). A webhook reading carries no status or content
//!   (kept as stored).

use shared_entities::reclassification::ReclassificationKind;

use crate::domain::entities::template_state::{
    AppliedReclassification, Change, Detection, ObservedTemplate, Revision, Signal, TemplateRecord,
    normalize_category,
};

/// `correct_category` only while it differs from `category`.
fn pending(category: Option<&str>, correct: Option<String>) -> Option<String> {
    correct.filter(|c| Some(c.as_str()) != category)
}

/// `None`: nothing new (same state, or a reading older than the stored one).
pub fn detect(current: Option<&TemplateRecord>, observed: &ObservedTemplate) -> Option<Detection> {
    let o = observed;
    let observed_category = normalize_category(o.category.as_deref());
    let meta_previous = normalize_category(o.previous_category.as_deref());
    let has_content = !o.content_sha256.is_empty();

    let Some(c) = current else {
        let category = observed_category;
        let correct = pending(
            category.as_deref(),
            normalize_category(o.correct_category.as_deref()),
        );
        let mut changes = vec![Change::FirstSeen];
        let mut signals = Vec::new();
        let mut applied = None;
        if let (Some(prev), Some(now)) = (&meta_previous, &category)
            && prev != now
        {
            changes.push(Change::CategoryApplied);
            signals.push(Signal {
                kind: ReclassificationKind::Applied,
                from: Some(prev.clone()),
                to: now.clone(),
                applies_at: None,
            });
            applied = Some(AppliedReclassification {
                from: Some(prev.clone()),
                to: now.clone(),
                at: o.observed_at,
            });
        }
        if let Some(to) = &correct {
            changes.push(Change::Impending);
            signals.push(Signal {
                kind: ReclassificationKind::Impending,
                from: category.clone(),
                to: to.clone(),
                applies_at: o.applies_at,
            });
        }
        let record = TemplateRecord {
            waba_id: o.waba_id.clone(),
            template_id: o.template_id.clone(),
            name: if o.name.is_empty() {
                o.template_id.clone()
            } else {
                o.name.clone()
            },
            language: o.language.clone(),
            status: o.status.clone(),
            category,
            impending_since: correct.as_ref().map(|_| o.observed_at),
            applies_at: correct.as_ref().and(o.applies_at),
            correct_category: correct,
            components: o.components.clone(),
            content_sha256: o.content_sha256.clone(),
            revision: 1,
            first_seen_at: o.observed_at,
            observed_at: o.observed_at,
            applied,
        };
        return Some(finish(record, changes, signals, meta_previous, true));
    };

    if o.observed_at < c.observed_at {
        return None;
    }
    let category = observed_category.or_else(|| c.category.clone());
    let correct = pending(
        category.as_deref(),
        normalize_category(o.correct_category.as_deref()),
    );
    let mut changes = Vec::new();
    let mut signals = Vec::new();
    let mut applied = c.applied.clone();
    let mut previous = None;

    let category_changed = category.is_some() && category != c.category;
    if category_changed {
        let to = category.clone().unwrap_or_default();
        let from = meta_previous
            .clone()
            .filter(|p| *p != to)
            .or_else(|| c.category.clone());
        changes.push(Change::CategoryApplied);
        signals.push(Signal {
            kind: ReclassificationKind::Applied,
            from: from.clone(),
            to: to.clone(),
            applies_at: None,
        });
        applied = Some(AppliedReclassification {
            from: from.clone(),
            to,
            at: o.observed_at,
        });
        previous = from;
    }
    let was_impending = c.correct_category.is_some();
    match &correct {
        Some(to) if category_changed || c.correct_category.as_ref() != Some(to) => {
            changes.push(Change::Impending);
            signals.push(Signal {
                kind: ReclassificationKind::Impending,
                from: category.clone(),
                to: to.clone(),
                applies_at: o.applies_at,
            });
        }
        None if was_impending && !category_changed => changes.push(Change::ImpendingCleared),
        _ => {}
    }
    let status = o.status.clone().or_else(|| c.status.clone());
    if status != c.status {
        changes.push(Change::StatusChanged);
    }
    let content_changed = has_content && o.content_sha256 != c.content_sha256;
    if content_changed {
        changes.push(Change::ContentChanged);
    }
    if changes.is_empty() {
        return None;
    }
    let impending_since = match &correct {
        Some(to) if !category_changed && c.correct_category.as_ref() == Some(to) => {
            c.impending_since
        }
        Some(_) => Some(o.observed_at),
        None => None,
    };
    let record = TemplateRecord {
        waba_id: o.waba_id.clone(),
        template_id: o.template_id.clone(),
        // A webhook may carry no name: keep the stored one.
        name: if o.name.is_empty() {
            c.name.clone()
        } else {
            o.name.clone()
        },
        language: o.language.clone().or_else(|| c.language.clone()),
        status,
        category,
        applies_at: correct.as_ref().and(o.applies_at.or(c.applies_at)),
        correct_category: correct,
        components: if has_content {
            o.components.clone()
        } else {
            c.components.clone()
        },
        content_sha256: if has_content {
            o.content_sha256.clone()
        } else {
            c.content_sha256.clone()
        },
        revision: c.revision + 1,
        first_seen_at: c.first_seen_at,
        observed_at: o.observed_at,
        impending_since,
        applied,
    };
    Some(finish(record, changes, signals, previous, false))
}

fn finish(
    record: TemplateRecord,
    changes: Vec<Change>,
    signals: Vec<Signal>,
    previous_category: Option<String>,
    first_seen: bool,
) -> Detection {
    let revision = Revision {
        template_id: record.template_id.clone(),
        revision: record.revision,
        observed_at: record.observed_at,
        previous_category: if changes.contains(&Change::CategoryApplied) {
            previous_category
        } else {
            None
        },
        changes,
        status: record.status.clone(),
        category: record.category.clone(),
        correct_category: record.correct_category.clone(),
        components: record.components.clone(),
    };
    Detection {
        record,
        revision,
        signals,
        first_seen,
    }
}
