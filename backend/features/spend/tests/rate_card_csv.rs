//! Seam 2: reading a Rate Card CSV (repo file or admin upload) and the
//! version history status. A bad file is refused whole, with the line.

use spend::domain::entities::rate_card::{
    Countries, CsvError, CsvProblem, EffectiveDate, RateCard, RateCardBook, RateCardSource,
    VersionStatus, parse_rate_card_csv,
};

const HEADER: &str =
    "market,countries,currency,marketing,utility,authentication,authentication_international";

fn csv(rows: &[&str]) -> String {
    let mut s = String::from(HEADER);
    for r in rows {
        s.push('\n');
        s.push_str(r);
    }
    s
}

fn problem(rows: &[&str]) -> CsvError {
    parse_rate_card_csv(&csv(rows)).unwrap_err()
}

#[test]
fn reads_markets_countries_and_rates_in_micros() {
    let text = format!(
        "# comment line\n\n{HEADER}\r\nNorth America,US ca,USD,0.025,0.0034,,\n\"Rest of Central & Eastern Europe\",AL AM,usd,0.086,0.0212,0.0212,0.1\nOther,*,USD,0.0604,,0,\n"
    );
    let markets = parse_rate_card_csv(&text).unwrap();
    assert_eq!(markets.len(), 3);
    let na = &markets[0];
    assert_eq!(na.market, "North America");
    assert_eq!(
        na.countries,
        Countries::Listed(vec!["US".into(), "CA".into()])
    );
    assert_eq!(na.currency, "USD");
    assert_eq!(na.rates.marketing, Some(25_000));
    assert_eq!(na.rates.utility, Some(3_400));
    assert_eq!(na.rates.authentication, None);
    assert_eq!(markets[1].market, "Rest of Central & Eastern Europe");
    assert_eq!(markets[1].currency, "USD");
    assert_eq!(markets[1].rates.authentication_international, Some(100_000));
    assert_eq!(markets[2].countries, Countries::EveryOther);
    // An explicit 0 is a real (free) rate, unlike an empty cell.
    assert_eq!(markets[2].rates.authentication, Some(0));
}

#[test]
fn the_repo_rate_card_reads_and_maps_every_country_once() {
    let text = include_str!("../rate_cards/2026-10-01.csv");
    let markets = parse_rate_card_csv(text).unwrap();
    assert!(markets.len() >= 40);
    let find = |c: &str| {
        markets
            .iter()
            .find(|m| matches!(&m.countries, Countries::Listed(l) if l.iter().any(|x| x == c)))
            .map(|m| m.market.as_str())
    };
    assert_eq!(find("BR"), Some("Brazil"));
    assert_eq!(find("US"), Some("North America"));
    assert_eq!(find("VN"), Some("Rest of Asia Pacific"));
    assert_eq!(find("MA"), Some("Morocco"));
    assert!(markets.iter().any(|m| m.countries == Countries::EveryOther));
}

#[test]
fn refuses_a_wrong_header() {
    let e =
        parse_rate_card_csv("market,countries,currency,marketing\nBrazil,BR,USD,0.1").unwrap_err();
    assert_eq!((e.line, e.problem), (1, CsvProblem::Header));
}

#[test]
fn refuses_a_file_without_markets() {
    let e = parse_rate_card_csv(&format!("{HEADER}\n")).unwrap_err();
    assert_eq!(e.problem, CsvProblem::NoMarkets);
    let e = parse_rate_card_csv("").unwrap_err();
    assert_eq!(e.problem, CsvProblem::Header);
}

#[test]
fn reports_the_line_of_the_bad_row() {
    let e = problem(&["Brazil,BR,USD,0.1,0.01,0.01,", "Chile,CL,USD,0.1,0.01"]);
    assert_eq!((e.line, e.problem), (3, CsvProblem::Columns));
}

#[test]
fn refuses_bad_rates() {
    for rate in ["-0.1", "abc", "0.1234567", "1e-3", "0,1", ".", "1.", "+0.1"] {
        let e = problem(&[&format!("Brazil,BR,USD,\"{rate}\",,,")]);
        assert_eq!((e.line, e.problem), (2, CsvProblem::Rate), "{rate}");
    }
}

#[test]
fn refuses_bad_countries() {
    for countries in ["", "BRA", "B1", "US,CA", "BR BR"] {
        let row = format!("\"Brazil\",\"{countries}\",USD,0.1,,,");
        let e = parse_rate_card_csv(&csv(&[&row])).unwrap_err();
        assert!(
            matches!(
                e.problem,
                CsvProblem::Country | CsvProblem::DuplicateCountry | CsvProblem::Columns
            ),
            "{countries}: {e:?}"
        );
    }
}

#[test]
fn a_country_belongs_to_one_market_only() {
    let e = problem(&["Brazil,BR,USD,0.1,,,", "South America,AR BR,USD,0.1,,,"]);
    assert_eq!((e.line, e.problem), (3, CsvProblem::DuplicateCountry));
}

#[test]
fn market_names_are_unique_and_not_empty() {
    let e = problem(&["Brazil,BR,USD,0.1,,,", "brazil,AR,USD,0.1,,,"]);
    assert_eq!((e.line, e.problem), (3, CsvProblem::DuplicateMarket));
    let e = problem(&[",BR,USD,0.1,,,"]);
    assert_eq!(e.problem, CsvProblem::Market);
}

#[test]
fn only_one_every_other_country_market() {
    let e = problem(&["Other,*,USD,0.1,,,", "Rest,*,USD,0.1,,,"]);
    assert_eq!((e.line, e.problem), (3, CsvProblem::DuplicateCountry));
}

#[test]
fn refuses_a_bad_currency() {
    for currency in ["", "US", "USDX", "U1D"] {
        let e = problem(&[&format!("Brazil,BR,{currency},0.1,,,")]);
        assert_eq!(e.problem, CsvProblem::Currency, "{currency}");
    }
}

#[test]
fn effective_dates_are_utc_days() {
    let d = EffectiveDate::parse("2027-01-01").unwrap();
    assert_eq!(d.as_str(), "2027-01-01");
    assert_eq!(d.starts_at(), 1_798_761_600);
    for bad in ["2027-1-1", "2027-02-30", "01/01/2027", "", "1999-12-31"] {
        assert!(EffectiveDate::parse(bad).is_none(), "{bad}");
    }
}

fn card(id: &str, effective: &str, source: RateCardSource, uploaded_at: i64) -> RateCard {
    RateCard {
        id: id.to_owned(),
        effective_from: EffectiveDate::parse(effective).unwrap(),
        source,
        uploaded_at,
        uploaded_by: None,
        reason: None,
        markets: parse_rate_card_csv(&csv(&["Other,*,USD,0.1,,,"])).unwrap(),
    }
}

#[test]
fn history_is_newest_first_with_a_status_per_version() {
    let jan_1 = 1_798_761_600;
    let book = RateCardBook::new(vec![
        card("jul", "2026-07-01", RateCardSource::Repo, 10),
        card("oct-repo", "2026-10-01", RateCardSource::Repo, 20),
        card("oct-fix", "2026-10-01", RateCardSource::Upload, 30),
        card("jan", "2027-01-01", RateCardSource::Upload, 40),
    ]);
    let history: Vec<(String, VersionStatus)> = book
        .history(jan_1 - 1)
        .into_iter()
        .map(|(c, s)| (c.id.clone(), s))
        .collect();
    assert_eq!(
        history,
        vec![
            ("jan".into(), VersionStatus::Scheduled),
            ("oct-fix".into(), VersionStatus::Active),
            ("oct-repo".into(), VersionStatus::Superseded),
            ("jul".into(), VersionStatus::Past),
        ]
    );
    let at_jan: Vec<VersionStatus> = book.history(jan_1).into_iter().map(|(_, s)| s).collect();
    assert_eq!(
        at_jan,
        vec![
            VersionStatus::Active,
            VersionStatus::Past,
            VersionStatus::Superseded,
            VersionStatus::Past,
        ]
    );
}
