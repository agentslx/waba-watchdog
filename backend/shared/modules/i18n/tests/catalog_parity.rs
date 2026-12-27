//! CI check (runs in `make test`): every locale catalog has exactly the keys of `en`.

use infra_i18n::{Catalog, KeyMismatch, Locale};

#[test]
fn every_embedded_locale_has_exactly_the_en_keys() {
    let catalog = Catalog::embedded().expect("embedded catalogs must load");
    let mismatches = catalog.key_mismatches();
    assert!(
        mismatches.is_empty(),
        "locale catalogs out of sync with en.ftl:\n{}",
        mismatches
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn reports_missing_and_extra_keys_per_locale() {
    let catalog = Catalog::from_sources(&[
        (Locale::En, "a = A\nb = B\n    .hint = H\n"),
        (Locale::Vi, "a = A\nc = C\n"),
    ])
    .unwrap();
    let vi: Vec<_> = catalog
        .key_mismatches()
        .into_iter()
        .filter(|m| m.locale == Locale::Vi)
        .collect();
    assert_eq!(
        vi,
        vec![KeyMismatch {
            locale: Locale::Vi,
            missing: vec!["b".into(), "b.hint".into()],
            extra: vec!["c".into()],
        }]
    );
}

#[test]
fn a_locale_without_catalog_misses_every_key() {
    let catalog = Catalog::from_sources(&[(Locale::En, "a = A\n")]).unwrap();
    let id = catalog
        .key_mismatches()
        .into_iter()
        .find(|m| m.locale == Locale::Id)
        .expect("id has no catalog");
    assert_eq!(id.missing, vec!["a".to_owned()]);
}
