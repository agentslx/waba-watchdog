//! Meta-Reported Spend from `pricing_analytics` (ticket 31): what Meta
//! reports per WABA and day (delivered volume always, cost when returned).

/// Coverage Watermark data kind of `pricing_analytics` polls. A poll mark of
/// this kind means Estimated Spend counters were supplied by the poller up
/// to that time; the status billing path consults it to avoid double billing.
pub const PRICING_ANALYTICS_KIND: &str = "pricing_analytics";

/// Coverage Watermark data kind of the daily `pricing_analytics` reconcile
/// for push-mode WABAs (Webhook, Tech Provider). Kept separate from
/// [`PRICING_ANALYTICS_KIND`] because a push-mode reconcile stores only
/// Meta-Reported Spend and never prices Estimated Spend counters.
pub const PRICING_ANALYTICS_RECONCILE_KIND: &str = "pricing_analytics_reconcile";

/// How a WABA's data arrives (the connection's Data Mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMode {
    Polling,
    Webhook,
    TechProvider,
}

impl SourceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Polling => "polling",
            Self::Webhook => "webhook",
            Self::TechProvider => "tech_provider",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "polling" => Self::Polling,
            "webhook" => Self::Webhook,
            "tech_provider" => Self::TechProvider,
            _ => return None,
        })
    }

    /// Polling-only WABAs have no webhook statuses: `pricing_analytics`
    /// supplies both Meta-Reported Spend and Estimated Spend every 30 min.
    pub fn polling_only(self) -> bool {
        matches!(self, Self::Polling)
    }
}

/// A system user token used to read Meta analytics. No `Debug`, no
/// `Display`: it must never be logged.
pub struct MetaToken(String);

impl MetaToken {
    /// Trimmed, 16..=2048 visible ASCII characters, no spaces.
    pub fn parse(raw: &str) -> Option<Self> {
        let token = raw.trim();
        let ok = (16..=2048).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| MetaToken(token.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// Meta's reported spend for one Category and Market of a day (ticket 39).
/// `cost_micros` is `None` when Meta did not return cost for this slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaBreakdown {
    pub market: String,
    pub category: String,
    pub volume: i64,
    pub cost_micros: Option<i64>,
}

/// Meta's reported spend for one WABA and day. `cost_micros` is `None`
/// when Meta did not return cost (e.g. a Solution Partner credit line).
/// `breakdown` splits the day by Market and Category (empty for rows stored
/// before the split existed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaReportedDay {
    pub date: String,
    pub waba_id: String,
    pub currency: String,
    pub volume: i64,
    pub cost_micros: Option<i64>,
    pub breakdown: Vec<MetaBreakdown>,
}
