//! Paddle Billing (developer.paddle.com, API version 1).
//!
//! - Checkout: client-side, Paddle.js overlay (`Paddle.Checkout.open` with
//!   `items`, `customer`, `customData.{workspace_id, workspace_token}`;
//!   Paddle copies the checkout's custom data to the Subscription). [`Paddle`] only prices
//!   the request; no API call.
//! - Agency: one base price plus two per-WABA prices as quantities: "extra
//!   WABA" for WABAs `included + 1 ..= bulk_from - 1` and "bulk WABA" from
//!   `bulk_from` on (Paddle has no tiered prices).
//! - API: `Authorization: Bearer <api key>`, `Paddle-Version: 1`; sandbox
//!   `https://sandbox-api.paddle.com`, live `https://api.paddle.com`.
//! - Webhooks: header `Paddle-Signature: ts=<unix>;h1=<hex>` where `h1` is
//!   HMAC-SHA256 over `<ts>:<raw body>` keyed with the destination secret
//!   (`pdl_ntfset_...`, used as is). Several `h1` may appear while a secret
//!   rotates; any match counts. `ts` must be within `tolerance_secs` of now.
//! - Discounts (`/discounts`): percentage (`amount` "1".."100") or flat
//!   (lowest currency unit + `currency_code`), `recur` +
//!   `maximum_recurring_intervals` (null = forever), `usage_limit`,
//!   `restrict_to` price ids (a Plan = its base price, Agency also its
//!   per-WABA prices), `expires_at` RFC 3339, `custom_data.note`. Always
//!   `enabled_for_checkout`. Expire = `status: archived`. A taken code is
//!   Paddle error `discount_code_conflict`.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use infra_clock::SharedClock;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{
    BillingCycle, Checkout, CheckoutCustomer, CheckoutItem, CheckoutRequest, CustomerId, Discount,
    DiscountAmount, DiscountDraft, DiscountId, DiscountStatus, Error, PaymentProvider, PlanPrice,
    PortalSession, SELF_SERVE_PLANS, Subscription, SubscriptionChange, SubscriptionId,
    SubscriptionStatus, WebhookEvent, WebhookEventType, WebhookRequest,
};

pub const SANDBOX_API: &str = "https://sandbox-api.paddle.com";
pub const LIVE_API: &str = "https://api.paddle.com";
/// Default allowed clock difference for `Paddle-Signature` `ts`.
pub const DEFAULT_TOLERANCE_SECS: i64 = 300;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Agency WABA tiers (from the Plan catalog, `billing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgencyTiers {
    /// WABAs in the base price.
    pub included: u32,
    /// First WABA billed at the bulk price.
    pub bulk_from: u32,
}

impl AgencyTiers {
    /// `(extra, bulk)` units for `total` WABAs.
    fn split(self, total: u32) -> (u32, u32) {
        let extra = total
            .min(self.bulk_from.saturating_sub(1))
            .saturating_sub(self.included);
        let bulk = total.saturating_sub(self.bulk_from.saturating_sub(1));
        (extra, bulk)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Line {
    /// Plan base price.
    Base(&'static str),
    ExtraWaba,
    BulkWaba,
}

/// Paddle price ids per Plan line and cycle.
#[derive(Debug, Clone)]
pub struct PriceBook {
    by_line: HashMap<(Line, BillingCycle), String>,
    by_price: HashMap<String, (Line, BillingCycle)>,
}

const LINES: [(&str, Line); 5] = [
    ("starter", Line::Base("starter")),
    ("pro", Line::Base("pro")),
    ("agency", Line::Base("agency")),
    ("agency_extra_waba", Line::ExtraWaba),
    ("agency_bulk_waba", Line::BulkWaba),
];

impl PriceBook {
    /// `"starter_monthly=pri_..,starter_annual=pri_..,..."`: keys
    /// `<starter|pro|agency|agency_extra_waba|agency_bulk_waba>_<monthly|annual>`,
    /// all ten required.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut by_line = HashMap::new();
        for pair in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (key, price) = pair
                .split_once('=')
                .ok_or_else(|| format!("price entry without '=': {pair}"))?;
            let (name, cycle) = if let Some(n) = key.strip_suffix("_monthly") {
                (n, BillingCycle::Monthly)
            } else if let Some(n) = key.strip_suffix("_annual") {
                (n, BillingCycle::Annual)
            } else {
                return Err(format!("price key needs _monthly or _annual: {key}"));
            };
            let line = LINES
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, l)| *l)
                .ok_or_else(|| format!("unknown price key: {key}"))?;
            let price = price.trim();
            if price.is_empty() {
                return Err(format!("empty price id for {key}"));
            }
            by_line.insert((line, cycle), price.to_owned());
        }
        for (name, line) in LINES {
            for cycle in [BillingCycle::Monthly, BillingCycle::Annual] {
                if !by_line.contains_key(&(line, cycle)) {
                    return Err(format!("missing price {name}_{}", cycle.as_str()));
                }
            }
        }
        let by_price = by_line.iter().map(|(k, v)| (v.clone(), *k)).collect();
        Ok(PriceBook { by_line, by_price })
    }

    fn price(&self, line: Line, cycle: BillingCycle) -> &str {
        &self.by_line[&(line, cycle)]
    }

    /// Price ids a discount restricted to `p` covers.
    fn discount_prices(&self, p: &PlanPrice) -> Vec<String> {
        let mut ids = vec![self.price(Line::Base(p.plan), p.cycle).to_owned()];
        if p.plan == "agency" {
            ids.push(self.price(Line::ExtraWaba, p.cycle).to_owned());
            ids.push(self.price(Line::BulkWaba, p.cycle).to_owned());
        }
        ids
    }

    /// Plans of a discount's `restrict_to` (base prices only; per-WABA and
    /// unknown ids, e.g. products set in the dashboard, are dropped).
    fn plan_prices(&self, ids: &[String]) -> Vec<PlanPrice> {
        let mut out: Vec<PlanPrice> = Vec::new();
        for id in ids {
            if let Some((Line::Base(plan), cycle)) = self.by_price.get(id) {
                let p = PlanPrice {
                    plan,
                    cycle: *cycle,
                };
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }
}

pub struct PaddleConfig {
    /// [`SANDBOX_API`], [`LIVE_API`], or a test server.
    pub api_base: String,
    pub api_key: String,
    pub webhook_secret: String,
    pub prices: PriceBook,
    pub agency: AgencyTiers,
    pub tolerance_secs: i64,
    pub clock: SharedClock,
}

pub struct Paddle {
    config: PaddleConfig,
    http: reqwest::Client,
}

impl Paddle {
    pub fn new(config: PaddleConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .expect("reqwest client builds");
        Paddle {
            config: PaddleConfig {
                api_base: config.api_base.trim_end_matches('/').to_owned(),
                ..config
            },
            http,
        }
    }

    fn items(
        &self,
        plan: &str,
        cycle: BillingCycle,
        quantity: u32,
    ) -> Result<Vec<CheckoutItem>, Error> {
        let plan = SELF_SERVE_PLANS
            .into_iter()
            .find(|p| *p == plan)
            .ok_or_else(|| Error::Invalid(format!("plan {plan} is not self-serve")))?;
        let prices = &self.config.prices;
        let item = |line, quantity| CheckoutItem {
            price_id: prices.price(line, cycle).to_owned(),
            quantity,
        };
        let mut items = vec![item(Line::Base(plan), 1)];
        if plan == "agency" {
            let tiers = self.config.agency;
            if quantity < tiers.included {
                return Err(Error::Invalid(format!(
                    "agency needs at least {} WABAs",
                    tiers.included
                )));
            }
            let (extra, bulk) = tiers.split(quantity);
            if extra > 0 {
                items.push(item(Line::ExtraWaba, extra));
            }
            if bulk > 0 {
                items.push(item(Line::BulkWaba, bulk));
            }
        } else if quantity != 1 {
            return Err(Error::Invalid(format!("{plan} has exactly one unit")));
        }
        Ok(items)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.config.api_base))
            .bearer_auth(&self.config.api_key)
            .header("Paddle-Version", "1")
    }

    /// Sends, maps 404 to `NotFound`, other failures to `Backend`/`Invalid`,
    /// and returns the `data` member.
    async fn send(&self, req: reqwest::RequestBuilder) -> Result<Value, Error> {
        let res = req
            .send()
            .await
            .map_err(|e| Error::Backend(e.to_string()))?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::NotFound);
        }
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_client_error() {
            let code = body["error"]["code"].as_str().unwrap_or("unknown");
            if code == "discount_code_conflict" {
                return Err(Error::Conflict(code.to_owned()));
            }
            return Err(Error::Invalid(format!("paddle {status}: {code}")));
        }
        if !status.is_success() {
            return Err(Error::Backend(format!("paddle {status}")));
        }
        Ok(body["data"].clone())
    }

    /// Body of a create or full update.
    fn discount_body(&self, d: &DiscountDraft) -> Result<Value, Error> {
        let (kind, amount, currency) = match &d.amount {
            DiscountAmount::Percent(p) if (1..=100).contains(p) => {
                ("percentage", p.to_string(), Value::Null)
            }
            DiscountAmount::Flat { cents, currency } if *cents > 0 && currency.len() == 3 => {
                ("flat", cents.to_string(), json!(currency))
            }
            _ => return Err(Error::Invalid("discount amount out of range".to_owned())),
        };
        if d.code
            .as_deref()
            .is_some_and(|c| !crate::valid_discount_code(c))
        {
            return Err(Error::Invalid(
                "discount code must be 1-32 letters or digits".to_owned(),
            ));
        }
        let restrict: Vec<String> = d
            .restrict_to
            .iter()
            .flat_map(|p| self.config.prices.discount_prices(p))
            .collect();
        let mut body = json!({
            "description": d.description,
            "enabled_for_checkout": true,
            "type": kind,
            "amount": amount,
            "currency_code": currency,
            "recur": d.recur,
            "maximum_recurring_intervals": if d.recur { json!(d.recurring_intervals) } else { Value::Null },
            "usage_limit": d.usage_limit,
            "restrict_to": if restrict.is_empty() { Value::Null } else { json!(restrict) },
            "expires_at": d.expires_at.map(format_rfc3339),
            "custom_data": d.note.as_ref().map(|n| json!({"note": n})),
        });
        if let Some(code) = &d.code {
            body["code"] = json!(code);
        }
        Ok(body)
    }

    fn discount(&self, data: Value) -> Result<Discount, Error> {
        let raw: RawDiscount =
            serde_json::from_value(data).map_err(|e| Error::Malformed(e.to_string()))?;
        let malformed = |m: String| Error::Malformed(m);
        let time = |s: &str| {
            parse_rfc3339_ms(s)
                .map(|ms| ms.div_euclid(1000))
                .ok_or_else(|| malformed(format!("bad time {s}")))
        };
        let bad_amount = || malformed(format!("bad amount {}", raw.amount));
        let amount = match raw.kind.as_str() {
            "percentage" => DiscountAmount::Percent(
                raw.amount.parse::<f64>().map_err(|_| bad_amount())?.round() as u32,
            ),
            "flat" | "flat_per_seat" => DiscountAmount::Flat {
                cents: raw.amount.parse().map_err(|_| bad_amount())?,
                currency: raw.currency_code.clone().unwrap_or_default(),
            },
            other => return Err(malformed(format!("unknown discount type {other}"))),
        };
        Ok(Discount {
            id: DiscountId::new(raw.id),
            status: if raw.status == "active" {
                DiscountStatus::Active
            } else {
                DiscountStatus::Archived
            },
            code: raw.code,
            description: raw.description,
            amount,
            recur: raw.recur,
            recurring_intervals: if raw.recur {
                raw.maximum_recurring_intervals
            } else {
                None
            },
            usage_limit: raw.usage_limit,
            restrict_to: self
                .config
                .prices
                .plan_prices(raw.restrict_to.as_deref().unwrap_or_default()),
            expires_at: raw.expires_at.as_deref().map(time).transpose()?,
            note: raw
                .custom_data
                .as_ref()
                .and_then(|d| d.get("note"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            times_used: raw.times_used,
            created_at: time(&raw.created_at)?,
            updated_at: time(&raw.updated_at)?,
        })
    }

    fn subscription(&self, data: Value) -> Result<Subscription, Error> {
        let raw: RawSubscription =
            serde_json::from_value(data).map_err(|e| Error::Malformed(e.to_string()))?;
        raw.into_port(&self.config.prices, self.config.agency)
    }
}

/// Paddle checkout languages (Paddle.js `settings.locale`) for our locales.
fn paddle_locale(tag: &str) -> Option<&'static str> {
    match tag {
        "en" => Some("en"),
        "es-419" | "es" => Some("es"),
        "pt-BR" => Some("pt-BR"),
        "zh-CN" => Some("zh-Hans"),
        // vi, id: no Paddle checkout translation; the browser default applies.
        _ => None,
    }
}

type HmacSha256 = Hmac<Sha256>;

fn mac(secret: &str, ts: i64, body: &str) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC takes any key");
    mac.update(ts.to_string().as_bytes());
    mac.update(b":");
    mac.update(body.as_bytes());
    mac
}

/// `Paddle-Signature` value for `body` at `ts` (as Paddle signs; tests,
/// replay scripts).
pub fn signature_header(secret: &str, ts: i64, body: &str) -> String {
    let h1 = hex::encode(mac(secret, ts, body).finalize().into_bytes());
    format!("ts={ts};h1={h1}")
}

fn verify_signature(secret: &str, header: &str, body: &str, now: i64, tolerance: i64) -> bool {
    let mut ts = None;
    let mut h1s = Vec::new();
    for part in header.split(';') {
        match part.trim().split_once('=') {
            Some(("ts", v)) => ts = v.parse::<i64>().ok(),
            Some(("h1", v)) => h1s.push(v),
            _ => {}
        }
    }
    let Some(ts) = ts else { return false };
    if (now - ts).abs() > tolerance || secret.is_empty() {
        return false;
    }
    h1s.into_iter().any(|h1| match hex::decode(h1) {
        // `verify_slice` compares in constant time.
        Ok(sig) => mac(secret, ts, body).verify_slice(&sig).is_ok(),
        Err(_) => false,
    })
}

/// Unix seconds to RFC 3339 UTC (`2027-01-31T00:00:00Z`).
pub fn format_rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// RFC 3339 timestamp to Unix milliseconds (`2027-01-01T00:00:00.123456Z`,
/// offsets allowed).
pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut ms = 0;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let first3: String = frac[..digits]
            .chars()
            .chain("000".chars())
            .take(3)
            .collect();
        ms = first3.parse::<i64>().ok()?;
        rest = &frac[digits..];
    }
    let offset_secs = match rest {
        "Z" | "z" => 0,
        o if o.len() == 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let oh: i64 = o[1..3].parse().ok()?;
            let om: i64 = o[4..6].parse().ok()?;
            let sign = if o.starts_with('-') { -1 } else { 1 };
            sign * (oh * 3600 + om * 60)
        }
        _ => return None,
    };
    // Days from civil (H. Hinnant).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec - offset_secs;
    Some(secs * 1000 + ms)
}

#[derive(Deserialize)]
struct RawEvent {
    event_id: String,
    event_type: String,
    occurred_at: String,
    data: Value,
}

#[derive(Deserialize)]
struct RawPrice {
    id: String,
}

#[derive(Deserialize)]
struct RawItem {
    quantity: u32,
    price: RawPrice,
}

#[derive(Deserialize)]
struct RawPeriod {
    ends_at: String,
}

#[derive(Deserialize)]
struct RawScheduledChange {
    action: String,
}

#[derive(Deserialize)]
struct RawDiscount {
    id: String,
    status: String,
    description: String,
    #[serde(default)]
    code: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    amount: String,
    #[serde(default)]
    currency_code: Option<String>,
    #[serde(default)]
    recur: bool,
    #[serde(default)]
    maximum_recurring_intervals: Option<u32>,
    #[serde(default)]
    usage_limit: Option<u32>,
    #[serde(default)]
    restrict_to: Option<Vec<String>>,
    #[serde(default)]
    expires_at: Option<String>,
    #[serde(default)]
    custom_data: Option<Value>,
    #[serde(default)]
    times_used: u32,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct RawDiscountRef {
    id: String,
}

#[derive(Deserialize)]
struct RawSubscription {
    id: String,
    status: String,
    customer_id: String,
    items: Vec<RawItem>,
    #[serde(default)]
    custom_data: Option<Value>,
    #[serde(default)]
    current_billing_period: Option<RawPeriod>,
    #[serde(default)]
    scheduled_change: Option<RawScheduledChange>,
    #[serde(default)]
    discount: Option<RawDiscountRef>,
}

impl RawSubscription {
    fn into_port(self, prices: &PriceBook, tiers: AgencyTiers) -> Result<Subscription, Error> {
        let malformed = |m: String| Error::Malformed(m);
        let mut base = None;
        let mut extra_units = 0;
        for item in &self.items {
            let (line, cycle) = *prices
                .by_price
                .get(&item.price.id)
                .ok_or_else(|| malformed(format!("unknown price id {}", item.price.id)))?;
            match line {
                Line::Base(plan) => {
                    if base.replace((plan, cycle, item.quantity)).is_some() {
                        return Err(malformed("two Plan prices on one subscription".to_owned()));
                    }
                }
                Line::ExtraWaba | Line::BulkWaba => extra_units += item.quantity,
            }
        }
        let (plan, cycle, base_quantity) =
            base.ok_or_else(|| malformed("subscription without a Plan price".to_owned()))?;
        let quantity = if plan == "agency" {
            tiers.included + extra_units
        } else {
            base_quantity
        };
        let status = match self.status.as_str() {
            "trialing" => SubscriptionStatus::Trialing,
            "active" => SubscriptionStatus::Active,
            "past_due" => SubscriptionStatus::PastDue,
            "paused" => SubscriptionStatus::Paused,
            "canceled" => SubscriptionStatus::Canceled,
            other => return Err(malformed(format!("unknown status {other}"))),
        };
        let current_period_ends_at = match self.current_billing_period {
            Some(p) => Some(
                parse_rfc3339_ms(&p.ends_at)
                    .ok_or_else(|| malformed(format!("bad time {}", p.ends_at)))?
                    .div_euclid(1000),
            ),
            None => None,
        };
        let custom = |key: &str| {
            self.custom_data
                .as_ref()
                .and_then(|d| d.get(key))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let (workspace_id, workspace_token) = (custom("workspace_id"), custom("workspace_token"));
        Ok(Subscription {
            id: SubscriptionId::new(self.id),
            customer_id: CustomerId::new(self.customer_id),
            workspace_id,
            workspace_token,
            plan: plan.to_owned(),
            cycle,
            status,
            quantity,
            current_period_ends_at,
            cancel_at_period_end: self.scheduled_change.is_some_and(|c| c.action == "cancel"),
            discount_id: self.discount.map(|d| DiscountId::new(d.id)),
        })
    }
}

fn event_type(t: &str) -> WebhookEventType {
    match t {
        "subscription.created" => WebhookEventType::SubscriptionCreated,
        "subscription.updated" => WebhookEventType::SubscriptionUpdated,
        "subscription.canceled" => WebhookEventType::SubscriptionCanceled,
        "subscription.past_due" => WebhookEventType::SubscriptionPastDue,
        "transaction.completed" => WebhookEventType::TransactionCompleted,
        "transaction.payment_failed" => WebhookEventType::TransactionPaymentFailed,
        other => WebhookEventType::Other(other.to_owned()),
    }
}

#[async_trait]
impl PaymentProvider for Paddle {
    fn create_checkout(&self, request: &CheckoutRequest) -> Result<Checkout, Error> {
        let items = self.items(&request.plan, request.cycle, request.quantity)?;
        Ok(Checkout {
            items,
            workspace_id: request.workspace_id.clone(),
            workspace_token: request.workspace_token.clone(),
            customer: match &request.customer_id {
                Some(id) => CheckoutCustomer::Id(id.clone()),
                None => CheckoutCustomer::Email(request.customer_email.clone()),
            },
            discount_code: request.discount_code.clone(),
            discount_id: request.discount_id.clone(),
            locale: paddle_locale(&request.locale).map(str::to_owned),
            success_url: request.return_url.clone(),
        })
    }

    async fn change_subscription(
        &self,
        id: &SubscriptionId,
        change: &SubscriptionChange,
    ) -> Result<Subscription, Error> {
        let items = self.items(&change.plan, change.cycle, change.quantity)?;
        let body = json!({ "items": items, "proration_billing_mode": "prorated_immediately" });
        let data = self
            .send(
                self.request(reqwest::Method::PATCH, &format!("/subscriptions/{id}"))
                    .json(&body),
            )
            .await?;
        self.subscription(data)
    }

    async fn customer_portal(&self, customer: &CustomerId) -> Result<PortalSession, Error> {
        let data = self
            .send(
                self.request(
                    reqwest::Method::POST,
                    &format!("/customers/{customer}/portal-sessions"),
                )
                .json(&json!({})),
            )
            .await?;
        let url = data["urls"]["general"]["overview"]
            .as_str()
            .ok_or_else(|| Error::Backend("portal session without a URL".to_owned()))?;
        Ok(PortalSession {
            url: url.to_owned(),
        })
    }

    async fn get_subscription(&self, id: &SubscriptionId) -> Result<Option<Subscription>, Error> {
        match self
            .send(self.request(reqwest::Method::GET, &format!("/subscriptions/{id}")))
            .await
        {
            Ok(data) => self.subscription(data).map(Some),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn verify_webhook(&self, request: &WebhookRequest) -> Result<WebhookEvent, Error> {
        let header = request
            .signature
            .as_deref()
            .ok_or(Error::InvalidSignature)?;
        let now = self.config.clock.now();
        if !verify_signature(
            &self.config.webhook_secret,
            header,
            &request.body,
            now,
            self.config.tolerance_secs,
        ) {
            return Err(Error::InvalidSignature);
        }
        let raw: RawEvent =
            serde_json::from_str(&request.body).map_err(|e| Error::Malformed(e.to_string()))?;
        let occurred_at_ms = parse_rfc3339_ms(&raw.occurred_at)
            .ok_or_else(|| Error::Malformed(format!("bad occurred_at {}", raw.occurred_at)))?;
        let subscription = if raw.event_type.starts_with("subscription.") {
            Some(self.subscription(raw.data)?)
        } else {
            None
        };
        Ok(WebhookEvent {
            id: raw.event_id,
            event_type: event_type(&raw.event_type),
            occurred_at_ms,
            subscription,
        })
    }

    async fn create_discount(&self, draft: &DiscountDraft) -> Result<Discount, Error> {
        let body = self.discount_body(draft)?;
        let data = self
            .send(
                self.request(reqwest::Method::POST, "/discounts")
                    .json(&body),
            )
            .await?;
        self.discount(data)
    }

    async fn update_discount(
        &self,
        id: &DiscountId,
        draft: &DiscountDraft,
    ) -> Result<Discount, Error> {
        let body = self.discount_body(draft)?;
        let data = self
            .send(
                self.request(reqwest::Method::PATCH, &format!("/discounts/{id}"))
                    .json(&body),
            )
            .await?;
        self.discount(data)
    }

    async fn archive_discount(&self, id: &DiscountId) -> Result<Discount, Error> {
        let data = self
            .send(
                self.request(reqwest::Method::PATCH, &format!("/discounts/{id}"))
                    .json(&json!({"status": "archived"})),
            )
            .await?;
        self.discount(data)
    }

    async fn get_discount(&self, id: &DiscountId) -> Result<Option<Discount>, Error> {
        match self
            .send(self.request(reqwest::Method::GET, &format!("/discounts/{id}")))
            .await
        {
            Ok(data) => self.discount(data).map(Some),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn find_discount(&self, code: &str) -> Result<Option<Discount>, Error> {
        if !crate::valid_discount_code(code) {
            return Ok(None);
        }
        // `code` is letters and digits only (checked above): no escaping.
        let data = self
            .send(self.request(
                reqwest::Method::GET,
                &format!("/discounts?code={code}&status=active,archived"),
            ))
            .await?;
        for item in data.as_array().cloned().unwrap_or_default() {
            let d = self.discount(item)?;
            if d.code
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(code))
            {
                return Ok(Some(d));
            }
        }
        Ok(None)
    }
}
