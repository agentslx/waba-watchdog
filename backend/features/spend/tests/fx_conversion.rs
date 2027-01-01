//! Seam 2: pure FX conversion (base EUR, crossing via EUR) and the conversion
//! use case with its per-request rate cache.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use async_trait::async_trait;
use spend::domain::entities::fx::FxRate;
use spend::domain::repositories::{FxRateRepository, RepoError};
use spend::domain::usecases::fx::{FxRateCache, convert_amount, utc_date};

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

#[test]
fn overflow_in_conversion_returns_none_instead_of_wrapping() {
    // 1 EUR = 1e26 * 1e12 scaled units exceeds i128::MAX when multiplied by micros.
    let huge = rate(&[("USD", "100000000000000000000000000")]);
    assert_eq!(huge.convert(i64::MAX, "EUR", "USD"), None);
}

struct CountingFx {
    rates: Vec<FxRate>,
    latest_calls: Mutex<Vec<String>>,
}

#[async_trait]
impl FxRateRepository for CountingFx {
    async fn rate_on(&self, date: &str) -> Result<Option<FxRate>, RepoError> {
        Ok(self.rates.iter().find(|r| r.date == date).cloned())
    }

    async fn latest_at_or_before(&self, date: &str) -> Result<Option<FxRate>, RepoError> {
        self.latest_calls.lock().unwrap().push(date.to_owned());
        Ok(self
            .rates
            .iter()
            .filter(|r| r.date.as_str() <= date)
            .max_by(|a, b| a.date.cmp(&b.date))
            .cloned())
    }

    async fn add(&self, _rate: &FxRate) -> Result<bool, RepoError> {
        Ok(true)
    }
}

#[tokio::test]
async fn convert_amount_queries_each_distinct_date_once_per_request() {
    let repo = CountingFx {
        rates: vec![rate(&[("USD", "1.25")])],
        latest_calls: Mutex::new(Vec::new()),
    };
    let mut cache: FxRateCache = HashMap::new();
    for date in [
        "2026-12-27",
        "2026-12-27",
        "2026-12-28",
        "2026-12-20",
        "2026-12-28",
        "2026-12-20",
    ] {
        let got = convert_amount(&repo, &mut cache, "EUR", date, "USD", 125_000)
            .await
            .unwrap();
        assert_eq!(got.converted, date != "2026-12-20");
    }
    assert_eq!(
        repo.latest_calls.lock().unwrap().as_slice(),
        ["2026-12-27", "2026-12-28", "2026-12-20"]
    );
}
