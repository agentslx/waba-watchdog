//! Seam 2: effective value of a feature flag from the catalog default and
//! the stored overrides, and the rules every catalog must keep.

use shared_entities::flag_catalog::{self, CATALOG};
use shared_entities::flags::{
    FlagDef, FlagScope, Lookup, check_catalog, effective, find, on_read_error,
};

const WS: FlagDef = FlagDef {
    name: "beta_page",
    default: false,
    scope: FlagScope::Workspace,
    client_visible: true,
    costly: false,
};
const WS_ON: FlagDef = FlagDef {
    name: "basic_page",
    default: true,
    ..WS
};
const GLOBAL_ONLY: FlagDef = FlagDef {
    name: "maintenance_banner",
    default: false,
    scope: FlagScope::Global,
    client_visible: true,
    costly: false,
};
const COSTLY: FlagDef = FlagDef {
    name: "ai_summary",
    default: false,
    costly: true,
    ..WS
};

#[test]
fn nothing_set_gives_the_default() {
    assert!(!effective(&WS, None, None));
    assert!(effective(&WS_ON, None, None));
}

#[test]
fn global_override_beats_the_default() {
    assert!(effective(&WS, Some(true), None));
    assert!(!effective(&WS_ON, Some(false), None));
}

#[test]
fn workspace_override_beats_global_and_default() {
    assert!(effective(&WS, Some(false), Some(true)));
    assert!(!effective(&WS_ON, Some(true), Some(false)));
    assert!(effective(&WS, None, Some(true)));
}

#[test]
fn global_scope_flag_ignores_workspace_values() {
    assert!(!effective(&GLOBAL_ONLY, None, Some(true)));
    assert!(effective(&GLOBAL_ONLY, Some(true), Some(false)));
}

#[test]
fn read_error_gives_the_default_but_costly_is_always_off() {
    assert!(!on_read_error(&WS));
    assert!(on_read_error(&WS_ON));
    // Even if a costly flag were (wrongly) declared on, an error means off.
    let costly_on = FlagDef {
        default: true,
        ..COSTLY
    };
    assert!(!on_read_error(&costly_on));
}

#[test]
fn find_looks_up_by_name() {
    let catalog = [WS, GLOBAL_ONLY];
    assert_eq!(
        find(&catalog, "beta_page").map(|d| d.name),
        Some("beta_page")
    );
    assert!(find(&catalog, "nope").is_none());
}

#[test]
fn lookup_answers_unknown_for_a_name_not_in_the_catalog() {
    let catalog = [WS];
    assert_eq!(Lookup::of(&catalog, "beta_page"), Lookup::Known(&WS));
    assert_eq!(Lookup::of(&catalog, "nope"), Lookup::Unknown);
}

#[test]
fn check_catalog_refuses_costly_defaults_on_duplicates_and_bad_names() {
    assert!(check_catalog(&[WS, WS_ON, GLOBAL_ONLY, COSTLY]).is_ok());
    let costly_on = FlagDef {
        default: true,
        ..COSTLY
    };
    assert!(check_catalog(&[costly_on]).is_err());
    assert!(check_catalog(&[WS, WS]).is_err());
    let bad = FlagDef {
        name: "Bad Name",
        ..WS
    };
    assert!(check_catalog(&[bad]).is_err());
}

#[test]
fn the_product_catalog_is_valid() {
    check_catalog(CATALOG).unwrap();
}

#[test]
fn the_product_catalog_turns_on_only_basic_features() {
    let default_of = |name: &str| find(CATALOG, name).unwrap().default;
    assert!(default_of(flag_catalog::LINT_RULES));
    assert!(!default_of(flag_catalog::AI_LINT));
    assert!(default_of(flag_catalog::WABA_CONNECTIONS));
    assert!(!default_of(flag_catalog::TECH_PROVIDER));
    assert!(!default_of(flag_catalog::APPEAL_PACK_AI_TEXT));
    for def in CATALOG.iter().filter(|d| d.costly) {
        assert!(!def.default, "{} calls an LLM: must default off", def.name);
    }
    assert!(find(CATALOG, flag_catalog::AI_LINT).unwrap().costly);
    assert!(
        find(CATALOG, flag_catalog::APPEAL_PACK_AI_TEXT)
            .unwrap()
            .costly
    );
}
