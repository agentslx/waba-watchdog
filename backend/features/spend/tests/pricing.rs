//! Seam 2: the pricing engine (`price_message`) over Rate Card versions.
//! Rules: recipient country -> Market -> rate of the Rate Card version
//! effective at the message time; Service: 1,000 free per calendar month
//! per Phone Number, then the Utility rate; unknown country, Market,
//! Category or rate -> unpriced, never guessed.

use spend::domain::entities::rate_card::{
    Category, EffectiveDate, RateCard, RateCardBook, RateCardSource, parse_rate_card_csv,
};
use spend::domain::usecases::price_message::{
    MessageToPrice, Price, SERVICE_FREE_PER_MONTH, Unpriced, price_message, service_month,
};

const HEADER: &str =
    "market,countries,currency,marketing,utility,authentication,authentication_international\n";

/// 2026-10-01T00:00:00Z
const OCT_1: i64 = 1_790_812_800;
/// 2027-01-01T00:00:00Z
const JAN_1: i64 = 1_798_761_600;
const HOUR: i64 = 3_600;

fn card(
    id: &str,
    effective: &str,
    source: RateCardSource,
    uploaded_at: i64,
    rows: &str,
) -> RateCard {
    RateCard {
        id: id.to_owned(),
        effective_from: EffectiveDate::parse(effective).unwrap(),
        source,
        uploaded_at,
        uploaded_by: None,
        reason: None,
        markets: parse_rate_card_csv(&format!("{HEADER}{rows}")).unwrap(),
    }
}

const OCT_ROWS: &str = "\
Brazil,BR,USD,0.0625,0.0068,0.0068,
North America,US CA,USD,0.025,0.0034,0.0135,
India,IN,USD,0.0118,0.0014,0.0014,0.028
Germany,DE,USD,0.1365,,,
Other,*,USD,0.0604,0.0077,0.0213,
";

fn october() -> RateCard {
    card(
        "2026-10-01.repo",
        "2026-10-01",
        RateCardSource::Repo,
        OCT_1 - 30 * 24 * HOUR,
        OCT_ROWS,
    )
}

fn book() -> RateCardBook {
    RateCardBook::new(vec![october()])
}

fn msg<'a>(at: i64, country: Option<&'a str>, category: Option<&'a str>) -> MessageToPrice<'a> {
    MessageToPrice {
        at,
        recipient_country: country,
        category,
        service_sent_before: 0,
    }
}

fn priced(price: Price) -> (i64, String, String, String) {
    match price {
        Price::Priced(p) => (p.amount.micros, p.amount.currency, p.market, p.rate_card_id),
        other => panic!("expected priced, got {other:?}"),
    }
}

fn unpriced(price: Price) -> Unpriced {
    match price {
        Price::Unpriced(reason) => reason,
        other => panic!("expected unpriced, got {other:?}"),
    }
}

#[test]
fn marketing_message_is_priced_at_its_market_rate() {
    let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("BR"), Some("marketing")));
    assert_eq!(
        priced(price),
        (
            62_500,
            "USD".into(),
            "Brazil".into(),
            "2026-10-01.repo".into()
        )
    );
}

#[test]
fn a_country_inside_a_market_group_takes_the_group_rate() {
    let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("CA"), Some("utility")));
    let (micros, _, market, _) = priced(price);
    assert_eq!((micros, market.as_str()), (3_400, "North America"));
}

#[test]
fn a_country_listed_nowhere_takes_the_card_s_every_other_country_market() {
    let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("KR"), Some("marketing")));
    let (micros, _, market, _) = priced(price);
    assert_eq!((micros, market.as_str()), (60_400, "Other"));
}

#[test]
fn without_an_every_other_country_market_an_unlisted_country_is_unpriced() {
    let only_brazil = RateCardBook::new(vec![card(
        "a",
        "2026-10-01",
        RateCardSource::Upload,
        OCT_1,
        "Brazil,BR,USD,0.0625,0.0068,0.0068,\n",
    )]);
    let price = price_message(
        &only_brazil,
        &msg(OCT_1 + HOUR, Some("KR"), Some("marketing")),
    );
    assert_eq!(unpriced(price), Unpriced::NoMarket);
}

#[test]
fn an_unknown_or_malformed_country_is_unpriced_never_guessed() {
    for country in [None, Some(""), Some("USA"), Some("1"), Some("B")] {
        let price = price_message(&book(), &msg(OCT_1 + HOUR, country, Some("marketing")));
        assert_eq!(unpriced(price), Unpriced::UnknownCountry, "{country:?}");
    }
}

#[test]
fn country_codes_match_in_any_letter_case() {
    let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("br"), Some("marketing")));
    assert_eq!(priced(price).2, "Brazil");
}

#[test]
fn an_unknown_category_is_unpriced_never_guessed() {
    for category in [
        None,
        Some(""),
        Some("marketing_lite"),
        Some("referral_conversion"),
        Some("promo"),
    ] {
        let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("BR"), category));
        assert_eq!(unpriced(price), Unpriced::UnknownCategory, "{category:?}");
    }
}

#[test]
fn an_empty_rate_cell_is_unpriced() {
    let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("DE"), Some("utility")));
    assert_eq!(unpriced(price), Unpriced::NoRate);
}

#[test]
fn categories_accept_meta_webhook_and_analytics_spellings() {
    for (category, micros) in [
        ("MARKETING", 11_800),
        ("Utility", 1_400),
        ("authentication", 1_400),
        ("authentication-international", 28_000),
        ("AUTHENTICATION_INTERNATIONAL", 28_000),
    ] {
        let price = price_message(&book(), &msg(OCT_1 + HOUR, Some("IN"), Some(category)));
        assert_eq!(priced(price).0, micros, "{category}");
    }
    assert_eq!(
        Category::from_meta("authentication-international"),
        Some(Category::AuthenticationInternational)
    );
    assert_eq!(Category::from_meta("service"), Some(Category::Service));
}

#[test]
fn a_message_before_the_first_version_is_unpriced() {
    let price = price_message(&book(), &msg(OCT_1 - 1, Some("BR"), Some("marketing")));
    assert_eq!(unpriced(price), Unpriced::NoRateCard);
    let empty = RateCardBook::new(vec![]);
    let price = price_message(&empty, &msg(OCT_1 + HOUR, Some("BR"), Some("marketing")));
    assert_eq!(unpriced(price), Unpriced::NoRateCard);
}

fn with_january() -> RateCardBook {
    let january = card(
        "2027-01-01.1798000000",
        "2027-01-01",
        RateCardSource::Upload,
        1_798_000_000,
        "Brazil,BR,USD,0.07,0.008,0.008,\nOther,*,USD,0.06,0.0077,0.0213,\n",
    );
    RateCardBook::new(vec![january, october()])
}

#[test]
fn the_version_effective_at_the_message_time_prices_it() {
    let book = with_january();
    let before = price_message(&book, &msg(JAN_1 - 1, Some("BR"), Some("marketing")));
    let at = price_message(&book, &msg(JAN_1, Some("BR"), Some("marketing")));
    let later = price_message(
        &book,
        &msg(JAN_1 + 40 * 24 * HOUR, Some("BR"), Some("marketing")),
    );
    assert_eq!(priced(before.clone()).0, 62_500);
    assert_eq!(priced(before).3, "2026-10-01.repo");
    assert_eq!(priced(at).0, 70_000);
    assert_eq!(priced(later).3, "2027-01-01.1798000000");
}

#[test]
fn a_newer_version_s_market_map_applies_from_its_date() {
    // January drops North America: US becomes "Other" from then on.
    let book = with_january();
    let oct = priced(price_message(
        &book,
        &msg(JAN_1 - 1, Some("US"), Some("utility")),
    ));
    let jan = priced(price_message(
        &book,
        &msg(JAN_1, Some("US"), Some("utility")),
    ));
    assert_eq!((oct.0, oct.2.as_str()), (3_400, "North America"));
    assert_eq!((jan.0, jan.2.as_str()), (7_700, "Other"));
}

#[test]
fn an_upload_for_the_same_date_supersedes_the_repo_version_and_later_uploads_win() {
    let fix = |id: &str, at: i64, rate: &str| {
        card(
            id,
            "2026-10-01",
            RateCardSource::Upload,
            at,
            &format!("Brazil,BR,USD,{rate},0.0068,0.0068,\n"),
        )
    };
    // Repo seeded after the uploads (a later deploy) still ranks below them.
    let mut repo = october();
    repo.uploaded_at = OCT_1 + 50 * HOUR;
    let book = RateCardBook::new(vec![
        fix("first", OCT_1 + 2 * HOUR, "0.07"),
        repo,
        fix("second", OCT_1 + 3 * HOUR, "0.08"),
    ]);
    let price = priced(price_message(
        &book,
        &msg(OCT_1 + 60 * HOUR, Some("BR"), Some("marketing")),
    ));
    assert_eq!((price.0, price.3.as_str()), (80_000, "second"));
}

fn service<'a>(at: i64, country: Option<&'a str>, before: u64) -> MessageToPrice<'a> {
    MessageToPrice {
        at,
        recipient_country: country,
        category: Some("service"),
        service_sent_before: before,
    }
}

#[test]
fn the_first_1000_service_messages_of_a_month_are_free() {
    assert_eq!(SERVICE_FREE_PER_MONTH, 1_000);
    for before in [0, 1, 999] {
        match price_message(&book(), &service(OCT_1 + HOUR, Some("BR"), before)) {
            Price::Free { market, .. } => assert_eq!(market.as_deref(), Some("Brazil")),
            other => panic!("expected free for {before}, got {other:?}"),
        }
    }
}

#[test]
fn service_messages_after_the_free_tier_cost_the_utility_rate() {
    for before in [1_000, 1_001, 50_000] {
        let price = price_message(&book(), &service(OCT_1 + HOUR, Some("BR"), before));
        match price {
            Price::Priced(p) => {
                assert_eq!(p.amount.micros, 6_800);
                assert_eq!(p.category, Category::Service);
                assert_eq!(p.market, "Brazil");
            }
            other => panic!("expected priced, got {other:?}"),
        }
    }
}

#[test]
fn a_free_tier_service_message_is_free_even_without_a_known_country() {
    match price_message(&book(), &service(OCT_1 + HOUR, None, 3)) {
        Price::Free { market, .. } => assert_eq!(market, None),
        other => panic!("expected free, got {other:?}"),
    }
}

#[test]
fn a_paid_service_message_follows_the_unpriced_rules() {
    let unknown = price_message(&book(), &service(OCT_1 + HOUR, None, 1_000));
    assert_eq!(unpriced(unknown), Unpriced::UnknownCountry);
    // Germany has no Utility rate on this card.
    let no_rate = price_message(&book(), &service(OCT_1 + HOUR, Some("DE"), 1_000));
    assert_eq!(unpriced(no_rate), Unpriced::NoRate);
}

#[test]
fn the_free_tier_counts_only_service_messages() {
    // A Utility message is billed whatever the Service count.
    let mut m = msg(OCT_1 + HOUR, Some("BR"), Some("utility"));
    m.service_sent_before = 0;
    assert_eq!(priced(price_message(&book(), &m)).0, 6_800);
}

#[test]
fn the_service_month_is_the_utc_calendar_month() {
    let nov_1 = 1_793_491_200; // 2026-11-01T00:00:00Z
    assert_eq!(service_month(OCT_1), "2026-10");
    assert_eq!(service_month(nov_1 - 1), "2026-10");
    assert_eq!(service_month(nov_1), "2026-11");
    assert_eq!(service_month(JAN_1 - 1), "2026-12");
    assert_eq!(service_month(JAN_1), "2027-01");
}
