//! Rate Card: Meta's list price per Market and Category, versioned by
//! effective date (ADR-0008: product-only). One version = one CSV:
//!
//! ```text
//! market,countries,currency,marketing,utility,authentication,authentication_international
//! North America,US CA,USD,0.025,0.0034,0.0135,
//! Other,*,USD,0.0604,0.0077,0.0213,
//! ```
//!
//! - `countries`: ISO 3166 alpha-2 codes separated by spaces (the country ->
//!   Market map of this version); `*` = every country not listed in another
//!   row (Meta's "Other"). A country is in one Market only.
//! - Rates: decimal price per delivered message in `currency`, at most 6
//!   decimals, stored as micros. Empty cell = no rate: such messages are
//!   unpriced, never guessed. No Service column: Service is free for the
//!   first 1,000 per month per Phone Number, then billed at the Utility rate
//!   (`usecases::price_message`).
//! - Lines starting with `#` and blank lines are ignored; fields may be
//!   double-quoted.
//! - A version starts at 00:00 UTC of its effective date. Several versions
//!   for the same date: an upload beats the repo file, a later upload beats
//!   an earlier one (corrections keep the history).

use chrono::NaiveDate;

/// Expected header, in this order.
pub const CSV_COLUMNS: [&str; 7] = [
    "market",
    "countries",
    "currency",
    "marketing",
    "utility",
    "authentication",
    "authentication_international",
];

/// Largest accepted file (bytes) and number of Markets.
pub const MAX_CSV_BYTES: usize = 128 * 1024;
pub const MAX_MARKETS: usize = 300;
/// Decimals a rate may have (micros).
const RATE_DECIMALS: usize = 6;
/// No Rate Card is older than Meta's per-message pricing era.
const FIRST_YEAR: i32 = 2020;

/// Meta's pricing Category of a message, as far as the Rate Card prices it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Marketing,
    Utility,
    Authentication,
    AuthenticationInternational,
    Service,
}

impl Category {
    /// Meta's spelling from webhooks (`authentication-international`) or
    /// `pricing_analytics` (`AUTHENTICATION_INTERNATIONAL`), any case.
    /// Anything else (`marketing_lite`, `referral_conversion`, group
    /// categories, ...) is `None`: unpriced until the Rate Card has a rate
    /// for it.
    pub fn from_meta(s: &str) -> Option<Self> {
        Some(
            match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
                "marketing" => Self::Marketing,
                "utility" => Self::Utility,
                "authentication" => Self::Authentication,
                "authentication_international" => Self::AuthenticationInternational,
                "service" => Self::Service,
                _ => return None,
            },
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Marketing => "marketing",
            Self::Utility => "utility",
            Self::Authentication => "authentication",
            Self::AuthenticationInternational => "authentication_international",
            Self::Service => "service",
        }
    }
}

/// First day a version applies (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectiveDate(NaiveDate);

impl EffectiveDate {
    /// `YYYY-MM-DD`, a real date from 2020 on.
    pub fn parse(s: &str) -> Option<Self> {
        if s.len() != 10 {
            return None;
        }
        let date = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
        use chrono::Datelike;
        (date.year() >= FIRST_YEAR && date.format("%Y-%m-%d").to_string() == s)
            .then_some(Self(date))
    }

    /// Unix seconds of 00:00 UTC that day.
    pub fn starts_at(&self) -> i64 {
        self.0
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc()
            .timestamp()
    }

    pub fn as_str(&self) -> String {
        self.0.format("%Y-%m-%d").to_string()
    }
}

/// Where a version came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RateCardSource {
    /// A CSV in the repo, seeded at deploy.
    Repo,
    /// Uploaded by an operator in the admin portal.
    Upload,
}

impl RateCardSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Repo => "repo",
            Self::Upload => "upload",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "repo" => Some(Self::Repo),
            "upload" => Some(Self::Upload),
            _ => None,
        }
    }
}

/// The operator who uploaded a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operator {
    pub id: String,
    pub email: String,
}

/// The countries of one Market.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Countries {
    /// Upper-case ISO 3166 alpha-2 codes.
    Listed(Vec<String>),
    /// Every country no other Market lists (`*`).
    EveryOther,
}

/// Rates in micros of the Market's currency; `None` = no rate (unpriced).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rates {
    pub marketing: Option<i64>,
    pub utility: Option<i64>,
    pub authentication: Option<i64>,
    pub authentication_international: Option<i64>,
}

impl Rates {
    /// The column that prices `category` (Service: none, see `price_message`).
    pub fn of(&self, category: Category) -> Option<i64> {
        match category {
            Category::Marketing => self.marketing,
            Category::Utility => self.utility,
            Category::Authentication => self.authentication,
            Category::AuthenticationInternational => self.authentication_international,
            Category::Service => None,
        }
    }
}

/// One row of a Rate Card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketRates {
    pub market: String,
    pub countries: Countries,
    /// ISO 4217, upper case.
    pub currency: String,
    pub rates: Rates,
}

/// One Rate Card version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateCard {
    /// Opaque, stable.
    pub id: String,
    pub effective_from: EffectiveDate,
    pub source: RateCardSource,
    /// Unix seconds it was stored (seeded or uploaded).
    pub uploaded_at: i64,
    pub uploaded_by: Option<Operator>,
    pub reason: Option<String>,
    pub markets: Vec<MarketRates>,
}

impl RateCard {
    /// The Market of an upper-case ISO alpha-2 `country` in this version.
    pub fn market_of(&self, country: &str) -> Option<&MarketRates> {
        self.markets
            .iter()
            .find(
                |m| matches!(&m.countries, Countries::Listed(l) if l.iter().any(|c| c == country)),
            )
            .or_else(|| {
                self.markets
                    .iter()
                    .find(|m| m.countries == Countries::EveryOther)
            })
    }

    /// Number of countries listed by name (`*` not counted).
    pub fn listed_countries(&self) -> usize {
        self.markets
            .iter()
            .map(|m| match &m.countries {
                Countries::Listed(l) => l.len(),
                Countries::EveryOther => 0,
            })
            .sum()
    }

    /// Which of two versions wins when both apply: later date, then upload
    /// over repo, then later upload.
    fn rank(&self) -> (EffectiveDate, RateCardSource, i64, &str) {
        (self.effective_from, self.source, self.uploaded_at, &self.id)
    }
}

/// Status of a version in the history, at a given time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionStatus {
    /// Prices messages sent now.
    Active,
    /// Starts later.
    Scheduled,
    /// Replaced by another version for the same date; never used.
    Superseded,
    /// Was active; a newer date applies now.
    Past,
}

impl VersionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Scheduled => "scheduled",
            Self::Superseded => "superseded",
            Self::Past => "past",
        }
    }
}

/// Every Rate Card version, ready to price.
#[derive(Debug, Clone, Default)]
pub struct RateCardBook {
    /// Highest rank first.
    cards: Vec<RateCard>,
}

impl RateCardBook {
    pub fn new(mut cards: Vec<RateCard>) -> Self {
        cards.sort_by(|a, b| b.rank().cmp(&a.rank()));
        Self { cards }
    }

    /// The version that prices a message sent at `at` (Unix seconds).
    pub fn effective_at(&self, at: i64) -> Option<&RateCard> {
        self.cards
            .iter()
            .find(|c| c.effective_from.starts_at() <= at)
    }

    pub fn get(&self, id: &str) -> Option<&RateCard> {
        self.cards.iter().find(|c| c.id == id)
    }

    /// Every version, newest date first (same date: the winning one
    /// first), with its status at `now`.
    pub fn history(&self, now: i64) -> Vec<(&RateCard, VersionStatus)> {
        let active = self.effective_at(now).map(|c| c.id.as_str());
        let mut seen_dates = Vec::new();
        self.cards
            .iter()
            .map(|c| {
                let status = if seen_dates.contains(&c.effective_from) {
                    VersionStatus::Superseded
                } else if c.effective_from.starts_at() > now {
                    VersionStatus::Scheduled
                } else if Some(c.id.as_str()) == active {
                    VersionStatus::Active
                } else {
                    VersionStatus::Past
                };
                seen_dates.push(c.effective_from);
                (c, status)
            })
            .collect()
    }
}

/// What is wrong with a Rate Card CSV.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvProblem {
    TooLarge,
    /// Missing or not [`CSV_COLUMNS`].
    Header,
    /// Not 7 fields, or a broken quote.
    Columns,
    Market,
    DuplicateMarket,
    Country,
    DuplicateCountry,
    Currency,
    Rate,
    NoMarkets,
    TooManyMarkets,
}

impl CsvProblem {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::Header => "header",
            Self::Columns => "columns",
            Self::Market => "market",
            Self::DuplicateMarket => "duplicate_market",
            Self::Country => "country",
            Self::DuplicateCountry => "duplicate_country",
            Self::Currency => "currency",
            Self::Rate => "rate",
            Self::NoMarkets => "no_markets",
            Self::TooManyMarkets => "too_many_markets",
        }
    }
}

/// A refused CSV: the problem and its 1-based line (0 = whole file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("rate card csv line {line}: {}", problem.as_str())]
pub struct CsvError {
    pub line: usize,
    pub problem: CsvProblem,
}

/// Reads a Rate Card CSV (format in the module docs). All or nothing.
pub fn parse_rate_card_csv(text: &str) -> Result<Vec<MarketRates>, CsvError> {
    let fail = |line, problem| CsvError { line, problem };
    if text.len() > MAX_CSV_BYTES {
        return Err(fail(0, CsvProblem::TooLarge));
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim_end_matches('\r')))
        .filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'));

    let (header_line, header) = rows.next().ok_or(fail(1, CsvProblem::Header))?;
    let header = fields(header).ok_or(fail(header_line, CsvProblem::Header))?;
    let header_ok = header.len() == CSV_COLUMNS.len()
        && header
            .iter()
            .zip(CSV_COLUMNS)
            .all(|(h, c)| h.trim().eq_ignore_ascii_case(c));
    if !header_ok {
        return Err(fail(header_line, CsvProblem::Header));
    }

    let mut markets: Vec<MarketRates> = Vec::new();
    let mut countries_seen: Vec<String> = Vec::new();
    let mut every_other_seen = false;
    for (line, row) in rows {
        let f = fields(row).ok_or(fail(line, CsvProblem::Columns))?;
        if f.len() != CSV_COLUMNS.len() {
            return Err(fail(line, CsvProblem::Columns));
        }
        if markets.len() == MAX_MARKETS {
            return Err(fail(line, CsvProblem::TooManyMarkets));
        }
        let market = f[0].trim();
        if market.is_empty() || market.chars().count() > 80 || market.chars().any(char::is_control)
        {
            return Err(fail(line, CsvProblem::Market));
        }
        if markets
            .iter()
            .any(|m| m.market.eq_ignore_ascii_case(market))
        {
            return Err(fail(line, CsvProblem::DuplicateMarket));
        }
        let countries = if f[1].trim() == "*" {
            if every_other_seen {
                return Err(fail(line, CsvProblem::DuplicateCountry));
            }
            every_other_seen = true;
            Countries::EveryOther
        } else {
            let mut listed = Vec::new();
            for code in f[1].split_whitespace() {
                if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
                    return Err(fail(line, CsvProblem::Country));
                }
                let code = code.to_ascii_uppercase();
                if countries_seen.contains(&code) {
                    return Err(fail(line, CsvProblem::DuplicateCountry));
                }
                countries_seen.push(code.clone());
                listed.push(code);
            }
            if listed.is_empty() {
                return Err(fail(line, CsvProblem::Country));
            }
            Countries::Listed(listed)
        };
        let currency = f[2].trim();
        if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Err(fail(line, CsvProblem::Currency));
        }
        let rate = |s: &str| parse_rate(s.trim()).map_err(|_| fail(line, CsvProblem::Rate));
        markets.push(MarketRates {
            market: market.to_owned(),
            countries,
            currency: currency.to_ascii_uppercase(),
            rates: Rates {
                marketing: rate(&f[3])?,
                utility: rate(&f[4])?,
                authentication: rate(&f[5])?,
                authentication_international: rate(&f[6])?,
            },
        });
    }
    if markets.is_empty() {
        return Err(fail(header_line, CsvProblem::NoMarkets));
    }
    Ok(markets)
}

/// Splits one CSV line; `None` on a broken quote.
pub(crate) fn fields(line: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    let mut at_start = true;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cur.push('"');
                }
                '"' => {
                    quoted = false;
                    // Only a separator or the end may follow a closing quote.
                    if !matches!(chars.peek(), None | Some(',')) {
                        return None;
                    }
                }
                c => cur.push(c),
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            '"' => return None,
            ',' => {
                out.push(std::mem::take(&mut cur));
                at_start = true;
            }
            c => {
                cur.push(c);
                at_start = false;
            }
        }
    }
    if quoted {
        return None;
    }
    out.push(cur);
    Some(out)
}

/// Empty = no rate; else a plain non-negative decimal (`0.0625`) -> micros.
fn parse_rate(s: &str) -> Result<Option<i64>, ()> {
    if s.is_empty() {
        return Ok(None);
    }
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty()
        || whole.len() > 6
        || !digits(whole)
        || !digits(frac)
        || frac.len() > RATE_DECIMALS
        || (s.contains('.') && frac.is_empty())
    {
        return Err(());
    }
    let whole: i64 = whole.parse().map_err(|_| ())?;
    let frac: i64 = format!("{frac:0<RATE_DECIMALS$}").parse().map_err(|_| ())?;
    Ok(Some(whole * 1_000_000 + frac))
}

/// Micros as a plain decimal, trailing zeros dropped (`62500` -> `0.0625`).
pub fn format_micros(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let m = micros.unsigned_abs();
    let frac = format!("{:06}", m % 1_000_000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{}", m / 1_000_000)
    } else {
        format!("{sign}{}.{frac}", m / 1_000_000)
    }
}
