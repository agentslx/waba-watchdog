//! The pricing engine: what one message costs at Meta's list rate. Pure;
//! the caller loads the [`RateCardBook`] (`usecases::rate_cards::load_book`)
//! and keeps the per-Phone Number Service count.
//!
//! Rules (spec "Billing state per message"):
//! 1. Category from Meta's string ([`Category::from_meta`]); unknown ->
//!    unpriced.
//! 2. Service: the first [`SERVICE_FREE_PER_MONTH`] Service messages of a
//!    Phone Number in a calendar month ([`service_month`], UTC) are free;
//!    later ones cost the Utility rate of the recipient's Market.
//! 3. Country (ISO 3166 alpha-2 from `ingest`, any case) -> Market of the
//!    Rate Card version effective at the message time -> rate of the
//!    Category. Missing country, version, Market or rate -> unpriced,
//!    never guessed.
//!
//! Not decided here: whether a status is billable at all (bill once on the
//! first `delivered`/`read`, never `sent -> failed`, Meta's free entry point
//! windows): that is the per-message billing state (ticket 29). List rates
//! only: Meta's volume tiers are ignored.

use crate::domain::entities::rate_card::{Category, MarketRates, RateCardBook};

/// Free Service messages per Phone Number per calendar month.
pub const SERVICE_FREE_PER_MONTH: u64 = 1_000;

/// One message to price.
#[derive(Debug, Clone, Copy)]
pub struct MessageToPrice<'a> {
    /// When it was sent (Unix seconds): picks the Rate Card version.
    pub at: i64,
    /// ISO 3166 alpha-2 of the recipient (`MessageStatus::recipient_country`).
    pub recipient_country: Option<&'a str>,
    /// Meta's pricing category (`pricing.category`).
    pub category: Option<&'a str>,
    /// Service messages of the same Phone Number already billed in the same
    /// [`service_month`] before this one. Ignored for other Categories.
    pub service_sent_before: u64,
}

/// An amount in micros (1/1,000,000) of `currency` (ISO 4217).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Amount {
    pub micros: i64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Priced {
    pub amount: Amount,
    pub market: String,
    /// The message's Category (Service stays Service, priced at Utility).
    pub category: Category,
    pub rate_card_id: String,
}

/// Why a message has no price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpriced {
    UnknownCategory,
    UnknownCountry,
    /// No Rate Card version was effective at the message time.
    NoRateCard,
    /// The version maps the country to no Market.
    NoMarket,
    /// The Market has no rate for the Category.
    NoRate,
}

impl Unpriced {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownCategory => "unknown_category",
            Self::UnknownCountry => "unknown_country",
            Self::NoRateCard => "no_rate_card",
            Self::NoMarket => "no_market",
            Self::NoRate => "no_rate",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Price {
    Priced(Priced),
    /// A Service message inside the monthly free tier. `market` when the
    /// country and Market are known (for spend by Market).
    Free {
        market: Option<String>,
        rate_card_id: Option<String>,
    },
    Unpriced(Unpriced),
}

fn market_of_at<'a>(
    book: &'a RateCardBook,
    at: i64,
    recipient_country: Option<&str>,
) -> Option<&'a MarketRates> {
    let country = recipient_country.and_then(country_code)?;
    book.effective_at(at)?.market_of(&country)
}

/// The Market name of the Rate Card effective at `at` for `recipient_country`.
pub fn market_name(
    book: &RateCardBook,
    at: i64,
    recipient_country: Option<&str>,
) -> Option<String> {
    market_of_at(book, at, recipient_country).map(|m| m.market.clone())
}

pub fn price_message(book: &RateCardBook, message: &MessageToPrice<'_>) -> Price {
    let Some(category) = message.category.and_then(Category::from_meta) else {
        return Price::Unpriced(Unpriced::UnknownCategory);
    };
    let country = message.recipient_country.and_then(country_code);
    let card = book.effective_at(message.at);
    let market = market_of_at(book, message.at, message.recipient_country);

    if category == Category::Service && message.service_sent_before < SERVICE_FREE_PER_MONTH {
        return Price::Free {
            market: market.map(|m| m.market.clone()),
            rate_card_id: card.map(|c| c.id.clone()),
        };
    }
    if country.is_none() {
        return Price::Unpriced(Unpriced::UnknownCountry);
    }
    let Some(card) = card else {
        return Price::Unpriced(Unpriced::NoRateCard);
    };
    let Some(market) = market else {
        return Price::Unpriced(Unpriced::NoMarket);
    };
    let rate_category = match category {
        Category::Service => Category::Utility,
        c => c,
    };
    match market.rates.of(rate_category) {
        Some(micros) => Price::Priced(Priced {
            amount: Amount {
                micros,
                currency: market.currency.clone(),
            },
            market: market.market.clone(),
            category,
            rate_card_id: card.id.clone(),
        }),
        None => Price::Unpriced(Unpriced::NoRate),
    }
}

/// Upper-case ISO alpha-2, or `None` if `s` is not two ASCII letters.
fn country_code(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic())).then(|| s.to_ascii_uppercase())
}

/// The calendar month (UTC) of the Service free tier: `YYYY-MM`. Counters
/// of Service messages per Phone Number are keyed by it.
pub fn service_month(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .map(|d| d.format("%Y-%m").to_string())
        .unwrap_or_default()
}
