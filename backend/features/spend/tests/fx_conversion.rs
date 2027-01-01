//! Seam 2: pure FX conversion (base EUR, crossing via EUR).

use std::collections::BTreeMap;

use spend::domain::entities::fx::FxRate;
use spend::domain::usecases::fx::utc_date;

fn rate(pairs: &[(&str, &str)]) -> FxRate {
    FxRate {
        date: "2026-12-27".into(),
        rates: pairs
            .iter()
            .map(|(code, value)| ((*code).to_owned(), (*value).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

#[test]
fn converts_between_non_eur_currencies_through_eur() {
    // 1 EUR = 1.25 USD = 0.80 GBP.
    let r = rate(&[("USD", "1.25"), ("GBP", "0.8")]);
    assert_eq!(r.convert(125_000, "USD", "GBP"), Some(80_000));
    assert_eq!(r.convert(125_000, "USD", "EUR"), Some(100_000));
    assert_eq!(r.convert(100_000, "EUR", "USD"), Some(125_000));
    assert_eq!(r.convert(100_000, "EUR", "EUR"), Some(100_000));
    assert_eq!(r.convert(62_500, "USD", "USD"), Some(62_500));
}

#[test]
fn rounds_to_the_nearest_micro_and_rejects_missing_or_bad_rates() {
    let r = rate(&[("USD", "1.25"), ("GBP", "0.8")]);
    // 123,457 USD / 1.25 * 0.8 = 79,012.48 GBP -> 79,012 micros.
    assert_eq!(r.convert(123_457, "USD", "GBP"), Some(79_012));
    assert_eq!(r.convert(100, "USD", "JPY"), None);
    assert_eq!(r.convert(100, "JPY", "USD"), None);
    let bad = rate(&[("USD", "0"), ("GBP", "abc")]);
    assert_eq!(bad.convert(100, "USD", "EUR"), None);
    assert_eq!(bad.convert(100, "EUR", "GBP"), None);
}

#[test]
fn utc_date_formats_unix_seconds_as_a_calendar_day() {
    // 2026-12-27T00:00:00Z.
    assert_eq!(utc_date(1_798_329_600), "2026-12-27");
    assert_eq!(utc_date(1_798_329_600 + 23 * 3_600), "2026-12-27");
    assert_eq!(utc_date(1_798_329_600 + 24 * 3_600), "2026-12-28");
}
