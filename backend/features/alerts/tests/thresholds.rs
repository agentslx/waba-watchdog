//! Seam 2: Alert threshold registry and effective-value resolution
//! (`entities::threshold`): Workspace override > admin default > code
//! default, typed per entry; and the Reclassification delivery rule that
//! reads them.

mod common;

use std::collections::BTreeMap;

use alerts::domain::entities::alert::Alert;
use alerts::domain::entities::threshold::{
    REGISTRY, Source, ThresholdDef, ThresholdError, ThresholdKind, ThresholdValue, Unit,
    check_registry, find, keys, reclassification_delivers, resolve,
};
use common::*;
use shared_entities::reclassification::ReclassificationKind;

/// A registry like later tickets will have (an int and a choice next to a
/// bool), so every kind is covered before a product entry needs it.
static TEST: &[ThresholdDef] = &[
    ThresholdDef {
        key: "spike_failures",
        rule: "frequency_cap",
        kind: ThresholdKind::Int {
            default: 20,
            min: 1,
            max: 10_000,
            unit: Unit::Count,
        },
    },
    ThresholdDef {
        key: "spike_level",
        rule: "frequency_cap",
        kind: ThresholdKind::Choice {
            default: "warning",
            options: &["info", "warning", "critical"],
        },
    },
    ThresholdDef {
        key: "spike_first",
        rule: "frequency_cap",
        kind: ThresholdKind::Bool { default: false },
    },
];

fn map(pairs: &[(&str, ThresholdValue)]) -> BTreeMap<String, ThresholdValue> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn int(v: i64) -> ThresholdValue {
    ThresholdValue::Int(v)
}

fn choice(v: &str) -> ThresholdValue {
    ThresholdValue::Choice(v.to_owned())
}

#[test]
fn without_any_setting_every_entry_has_its_code_default() {
    let t = resolve(TEST, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(t.int("spike_failures"), 20);
    assert_eq!(t.choice("spike_level"), "warning");
    assert!(!t.bool("spike_first"));
    for e in t.items() {
        assert_eq!(e.source, Source::Code);
        assert_eq!(e.default_source, Source::Code);
        assert_eq!(e.default, e.def.code_default());
        assert_eq!(e.admin, None);
        assert_eq!(e.workspace, None);
    }
    // In registry order.
    let order: Vec<&str> = t.items().iter().map(|e| e.def.key).collect();
    assert_eq!(order, ["spike_failures", "spike_level", "spike_first"]);
}

#[test]
fn an_admin_default_replaces_the_code_default() {
    let admin = map(&[("spike_failures", int(50))]);
    let t = resolve(TEST, &admin, &BTreeMap::new());
    let e = t.get("spike_failures").unwrap();
    assert_eq!(e.value, int(50));
    assert_eq!(e.source, Source::Admin);
    assert_eq!(e.default, int(50));
    assert_eq!(e.default_source, Source::Admin);
    assert_eq!(t.get("spike_level").unwrap().source, Source::Code);
}

#[test]
fn a_workspace_override_wins_over_the_admin_default() {
    let admin = map(&[
        ("spike_failures", int(50)),
        ("spike_level", choice("critical")),
    ]);
    let ws = map(&[("spike_failures", int(5))]);
    let t = resolve(TEST, &admin, &ws);
    let e = t.get("spike_failures").unwrap();
    assert_eq!(e.value, int(5));
    assert_eq!(e.source, Source::Workspace);
    // What "use default" falls back to.
    assert_eq!(e.default, int(50));
    assert_eq!(e.default_source, Source::Admin);
    assert_eq!(e.workspace, Some(int(5)));
    assert_eq!(t.choice("spike_level"), "critical");
}

#[test]
fn a_workspace_override_also_wins_over_the_code_default() {
    let ws = map(&[("spike_first", ThresholdValue::Bool(true))]);
    let t = resolve(TEST, &BTreeMap::new(), &ws);
    assert!(t.bool("spike_first"));
    assert_eq!(t.get("spike_first").unwrap().source, Source::Workspace);
    assert_eq!(
        t.get("spike_first").unwrap().default,
        ThresholdValue::Bool(false)
    );
}

#[test]
fn stored_values_that_no_longer_fit_fall_through_to_the_next_level() {
    // A narrowed range, a removed option, a changed kind, a removed entry:
    // never applied, never an error.
    let admin = map(&[
        ("spike_failures", int(20_000)),
        ("spike_level", choice("panic")),
        ("gone", int(1)),
    ]);
    let ws = map(&[
        ("spike_failures", choice("many")),
        ("spike_first", int(1)),
        ("spike_level", choice("info")),
    ]);
    let t = resolve(TEST, &admin, &ws);
    let f = t.get("spike_failures").unwrap();
    assert_eq!((f.value.clone(), f.source), (int(20), Source::Code));
    assert_eq!(f.admin, None);
    assert_eq!(f.workspace, None);
    assert_eq!(t.choice("spike_level"), "info");
    assert!(!t.bool("spike_first"));
    assert!(t.get("gone").is_none());
    assert_eq!(t.items().len(), 3);
}

#[test]
fn values_are_checked_against_their_entry() {
    let failures = find(TEST, "spike_failures").unwrap();
    assert_eq!(failures.check(&int(1)), Ok(int(1)));
    assert_eq!(failures.check(&int(10_000)), Ok(int(10_000)));
    assert_eq!(failures.check(&int(0)), Err(ThresholdError::InvalidValue));
    assert_eq!(
        failures.check(&int(10_001)),
        Err(ThresholdError::InvalidValue)
    );
    assert_eq!(
        failures.check(&ThresholdValue::Bool(true)),
        Err(ThresholdError::InvalidValue)
    );
    let level = find(TEST, "spike_level").unwrap();
    assert_eq!(level.check(&choice("critical")), Ok(choice("critical")));
    assert_eq!(
        level.check(&choice("Critical")),
        Err(ThresholdError::InvalidValue)
    );
    assert_eq!(level.check(&int(1)), Err(ThresholdError::InvalidValue));
    let first = find(TEST, "spike_first").unwrap();
    assert_eq!(
        first.check(&ThresholdValue::Bool(true)),
        Ok(ThresholdValue::Bool(true))
    );
    assert_eq!(
        first.check(&choice("true")),
        Err(ThresholdError::InvalidValue)
    );
    assert!(find(TEST, "nope").is_none());
}

#[test]
fn the_product_registry_is_well_formed() {
    check_registry(REGISTRY).unwrap();
    check_registry(TEST).unwrap();
    assert_eq!(
        keys(REGISTRY),
        [
            "reclassification_min_severity",
            "reclassification_notify_first_seen",
            "quality_min_rating",
            "quality_notify_first_seen",
            "budget_warning_percent",
            "budget_exceeded_percent",
            "frequency_cap_failures",
            "frequency_cap_window_minutes",
            "frequency_cap_cooldown_minutes"
        ]
    );
    let t = resolve(REGISTRY, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(t.int("frequency_cap_failures"), 20);
    assert_eq!(t.int("frequency_cap_window_minutes"), 15);
    assert_eq!(t.int("frequency_cap_cooldown_minutes"), 60);
}

#[test]
fn a_malformed_registry_is_refused() {
    static DUP: &[ThresholdDef] = &[
        ThresholdDef {
            key: "a",
            rule: "r",
            kind: ThresholdKind::Bool { default: true },
        },
        ThresholdDef {
            key: "a",
            rule: "r",
            kind: ThresholdKind::Bool { default: true },
        },
    ];
    static BAD_DEFAULT: &[ThresholdDef] = &[ThresholdDef {
        key: "b",
        rule: "r",
        kind: ThresholdKind::Int {
            default: 0,
            min: 1,
            max: 5,
            unit: Unit::Minutes,
        },
    }];
    static BAD_CHOICE: &[ThresholdDef] = &[ThresholdDef {
        key: "c",
        rule: "r",
        kind: ThresholdKind::Choice {
            default: "x",
            options: &["y"],
        },
    }];
    static BAD_KEY: &[ThresholdDef] = &[ThresholdDef {
        key: "Bad.Key",
        rule: "r",
        kind: ThresholdKind::Bool { default: true },
    }];
    for r in [DUP, BAD_DEFAULT, BAD_CHOICE, BAD_KEY] {
        assert!(check_registry(r).is_err());
    }
}

fn alert(kind: ReclassificationKind, to: &str, first_seen: bool) -> Alert {
    let mut s = signal(kind, to, 1);
    s.first_seen = first_seen;
    Alert::from_reclassification("0000000001aa".into(), "sig", &s, T0)
}

#[test]
fn by_default_every_reclassification_is_delivered_except_first_seen_ones() {
    let t = resolve(REGISTRY, &BTreeMap::new(), &BTreeMap::new());
    use ReclassificationKind::*;
    assert!(reclassification_delivers(
        &alert(Impending, "MARKETING", false),
        &t
    ));
    assert!(reclassification_delivers(
        &alert(Applied, "MARKETING", false),
        &t
    ));
    assert!(reclassification_delivers(
        &alert(Applied, "UTILITY", false),
        &t
    ));
    assert!(!reclassification_delivers(
        &alert(Applied, "MARKETING", true),
        &t
    ));
}

#[test]
fn minimum_severity_keeps_lower_alerts_in_the_app() {
    use ReclassificationKind::*;
    let t = resolve(
        REGISTRY,
        &BTreeMap::new(),
        &map(&[("reclassification_min_severity", choice("warning"))]),
    );
    assert!(!reclassification_delivers(
        &alert(Applied, "UTILITY", false),
        &t
    ));
    assert!(reclassification_delivers(
        &alert(Impending, "MARKETING", false),
        &t
    ));
    let t = resolve(
        REGISTRY,
        &map(&[("reclassification_min_severity", choice("critical"))]),
        &BTreeMap::new(),
    );
    assert!(!reclassification_delivers(
        &alert(Impending, "MARKETING", false),
        &t
    ));
    assert!(reclassification_delivers(
        &alert(Applied, "MARKETING", false),
        &t
    ));
}

#[test]
fn first_seen_reclassifications_can_be_delivered_too() {
    use ReclassificationKind::*;
    let t = resolve(
        REGISTRY,
        &BTreeMap::new(),
        &map(&[(
            "reclassification_notify_first_seen",
            ThresholdValue::Bool(true),
        )]),
    );
    assert!(reclassification_delivers(
        &alert(Applied, "MARKETING", true),
        &t
    ));
    // Severity still applies.
    let t = resolve(
        REGISTRY,
        &map(&[("reclassification_min_severity", choice("critical"))]),
        &map(&[(
            "reclassification_notify_first_seen",
            ThresholdValue::Bool(true),
        )]),
    );
    assert!(!reclassification_delivers(
        &alert(Applied, "UTILITY", true),
        &t
    ));
}
