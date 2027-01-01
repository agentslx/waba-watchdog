//! Meta Graph API client for the WhatsApp Business Management API: token
//! inspection, WABAs, Phone Numbers, Templates. Product only (ADR-0008).
//!
//! ```ignore
//! let graph = GraphClient::new(infra.http.clone(), &config.meta_graph_url); // Infra::from_config
//! let token = graph.debug_token(user_token).await?;     // scopes + WABA ids the token may read
//! let waba = graph.waba(user_token, "102290129340398").await?;
//! let phones = graph.phone_numbers(user_token, &waba.id).await?;   // all pages
//! ```
//!
//! - Rate limits: throttled answers (codes 4, 17, 32, 613, 80004, 80008,
//!   130429, HTTP 429) and transient ones (codes 1, 2, `is_transient`, 5xx)
//!   are retried with backoff, honoring `Retry-After` and
//!   `X-Business-Use-Case-Usage` (`estimated_time_to_regain_access`). A wait
//!   longer than [`RetryPolicy::max_wait`] is not slept: the call fails with
//!   [`Error::RateLimited`] (see `throttle.rs`).
//! - Tokens travel in the `Authorization` header, never in a logged URL.
//!   `debug_token` needs the token as a query value too: errors never carry
//!   URLs (`reqwest::Error::without_url`), and nothing here logs requests.
//! - Meta ids are strings end to end.
//! - Webhook Data Mode: [`GraphClient::subscribe_app`] (`POST
//!   /{waba}/subscribed_apps`, the app that owns the token) and
//!   [`GraphClient::check_app_secret`] (App ID + App Secret as an app
//!   access token). These are the only writes; they set up our own data
//!   feed and never change the customer's messaging.
//! - Tech Provider Data Mode (Embedded Signup): [`GraphClient::exchange_code`]
//!   turns the signup's authorization code into a business token.
//! - Tests: feature `fake` ([`fake::FakeMeta`], a wiremock Graph server).

pub mod throttle;

#[cfg(feature = "fake")]
pub mod fake;

use std::time::Duration;

use reqwest::{Client, Method, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;

pub use throttle::RetryPolicy;
use throttle::{Class, classify, parse_error, wait_hint};

/// Graph API version we call. Bump with Meta's version lifecycle.
pub const GRAPH_API_VERSION: &str = "v24.0";

/// Production base URL (`META_GRAPH_URL` overrides it, e.g. a fake server).
pub const DEFAULT_BASE_URL: &str = "https://graph.facebook.com/v24.0";

/// The scope a read-only connection needs.
pub const SCOPE_MANAGEMENT: &str = "whatsapp_business_management";
/// The scope that allows sending messages (not needed, not wanted).
pub const SCOPE_MESSAGING: &str = "whatsapp_business_messaging";

/// Stop following `paging.next` after this many pages (guards a loop).
const MAX_PAGES: usize = 50;
const PAGE_SIZE: &str = "100";
/// Template fields we read (snapshots need `components`; Reclassification
/// detection needs `correct_category` and `previous_category`).
const TEMPLATE_FIELDS: &str =
    "id,name,language,status,category,correct_category,previous_category,components";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("access token is invalid, expired or revoked")]
    InvalidToken,
    #[error("the token lacks a permission for this call (code {code})")]
    PermissionDenied { code: i64 },
    #[error("object does not exist or is not visible to the token")]
    NotFound,
    /// Throttled and Meta's wait is longer than we sleep. `retry_after` is
    /// Meta's hint, when it gave one.
    #[error("rate limited by Meta")]
    RateLimited { retry_after: Option<Duration> },
    /// Transport failure or a transient Meta error that outlived retries.
    #[error("Meta Graph API unavailable: {0}")]
    Unavailable(String),
    #[error("Graph API error (HTTP {status}, code {code}): {message}")]
    Api {
        status: u16,
        code: i64,
        message: String,
    },
    #[error("unexpected Graph API response: {0}")]
    Decode(String),
    /// [`GraphClient::exchange_code`]: the code is unknown, used, expired
    /// or was issued to another app.
    #[error("authorization code is invalid, used or expired")]
    InvalidCode,
}

/// `GET /debug_token`: what a token is and what it may read.
#[derive(Debug, Clone, Deserialize)]
pub struct TokenInfo {
    #[serde(default)]
    pub is_valid: bool,
    #[serde(default)]
    pub app_id: Option<String>,
    /// `SYSTEM_USER`, `USER`, ...
    #[serde(default, rename = "type")]
    pub token_type: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub granular_scopes: Vec<GranularScope>,
    /// Unix seconds; 0 = never.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GranularScope {
    pub scope: String,
    /// Asset ids (WABA ids for the WhatsApp scopes). `None` = all assets the
    /// token's user can reach (Meta does not list them).
    #[serde(default)]
    pub target_ids: Option<Vec<String>>,
}

impl TokenInfo {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }

    /// WABA ids listed for `whatsapp_business_management`; empty when Meta
    /// does not list targets.
    pub fn waba_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .granular_scopes
            .iter()
            .filter(|g| g.scope == SCOPE_MANAGEMENT)
            .filter_map(|g| g.target_ids.clone())
            .flatten()
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }
}

/// A WhatsApp Business Account.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Waba {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    /// ISO 4217, Meta's billing currency of the WABA.
    #[serde(default)]
    pub currency: Option<String>,
    /// Meta's numeric time zone id, as a string.
    #[serde(default)]
    pub timezone_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PhoneNumber {
    pub id: String,
    #[serde(default)]
    pub display_phone_number: Option<String>,
    #[serde(default)]
    pub verified_name: Option<String>,
    /// `GREEN`, `YELLOW`, `RED`, `UNKNOWN`.
    #[serde(default)]
    pub quality_rating: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MessageTemplate {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    /// `MARKETING`, `UTILITY`, `AUTHENTICATION`.
    #[serde(default)]
    pub category: Option<String>,
    /// Meta's view of the right Category when it differs (Impending
    /// Reclassification); absent or equal to `category` otherwise.
    #[serde(default)]
    pub correct_category: Option<String>,
    /// The Category before Meta's last change, when Meta gives it.
    #[serde(default)]
    pub previous_category: Option<String>,
    /// Meta's `components` array as is (header, body, footer, buttons).
    #[serde(default)]
    pub components: Option<serde_json::Value>,
}

/// One `pricing_analytics` data point (HALF_HOUR granularity).
/// `cost_micros` is `None` when Meta did not return cost (e.g. a Solution
/// Partner credit line).
/// One `template_analytics` daily data point for a Template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateAnalyticsPoint {
    pub template_id: String,
    /// Unix seconds of the day start (UTC).
    pub start: i64,
    pub sent: i64,
    pub delivered: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricingDataPoint {
    pub start: i64,
    pub country: Option<String>,
    pub pricing_type: Option<String>,
    pub pricing_category: Option<String>,
    pub volume: i64,
    pub cost_micros: Option<i64>,
}

#[derive(Deserialize)]
struct RawPricingPoint {
    start: i64,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    pricing_type: Option<String>,
    #[serde(default)]
    pricing_category: Option<String>,
    #[serde(default)]
    volume: i64,
    #[serde(default)]
    cost: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Success {
    #[serde(default)]
    success: bool,
}

#[derive(Deserialize)]
struct DataEnvelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
    #[serde(default)]
    paging: Option<Paging>,
}

#[derive(Deserialize)]
struct Paging {
    #[serde(default)]
    cursors: Option<Cursors>,
    #[serde(default)]
    next: Option<String>,
}

#[derive(Deserialize)]
struct Cursors {
    #[serde(default)]
    after: Option<String>,
}

/// Graph API client over the shared `infra_http` client. Cheap to clone.
#[derive(Clone)]
pub struct GraphClient {
    http: Client,
    base_url: String,
    retry: RetryPolicy,
}

impl GraphClient {
    /// `base_url` = [`DEFAULT_BASE_URL`] in production (version included).
    pub fn new(http: Client, base_url: impl Into<String>) -> Self {
        GraphClient {
            http,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            retry: RetryPolicy::default(),
        }
    }

    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// What `token` is: validity, scopes, WABA ids it may read.
    pub async fn debug_token(&self, token: &str) -> Result<TokenInfo, Error> {
        let page: DataEnvelope<TokenInfo> = self
            .get(token, "debug_token", &[("input_token", token)])
            .await?;
        Ok(page.data)
    }

    pub async fn waba(&self, token: &str, waba_id: &str) -> Result<Waba, Error> {
        self.get(
            token,
            waba_id,
            &[("fields", "id,name,currency,timezone_id")],
        )
        .await
    }

    /// Every Phone Number of the WABA (all pages).
    pub async fn phone_numbers(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<PhoneNumber>, Error> {
        self.get_all(
            token,
            &format!("{waba_id}/phone_numbers"),
            "id,display_phone_number,verified_name,quality_rating",
        )
        .await
    }

    /// Every Template of the WABA (all pages).
    pub async fn message_templates(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<MessageTemplate>, Error> {
        self.get_all(
            token,
            &format!("{waba_id}/message_templates"),
            TEMPLATE_FIELDS,
        )
        .await
    }

    /// Delivered-message pricing breakdown of the WABA over `[start, end]`
    /// (Unix seconds), HALF_HOUR granularity, broken down by pricing
    /// category, pricing type and country. Cost is `None` when Meta hides it.
    pub async fn pricing_analytics(
        &self,
        token: &str,
        waba_id: &str,
        start: i64,
        end: i64,
    ) -> Result<Vec<PricingDataPoint>, Error> {
        #[derive(Deserialize)]
        struct Envelope {
            #[serde(default)]
            pricing_analytics: Option<Analytics>,
        }
        #[derive(Deserialize)]
        struct Analytics {
            #[serde(default)]
            data: Vec<Group>,
        }
        #[derive(Deserialize)]
        struct Group {
            #[serde(default)]
            data_points: Vec<RawPricingPoint>,
        }
        let fields = format!(
            "pricing_analytics.start({start}).end({end}).granularity(HALF_HOUR).dimensions(PRICING_CATEGORY,PRICING_TYPE,COUNTRY)"
        );
        let envelope: Envelope = self
            .get(token, waba_id, &[("fields", fields.as_str())])
            .await?;
        let groups = envelope
            .pricing_analytics
            .map(|a| a.data)
            .unwrap_or_default();
        Ok(groups
            .into_iter()
            .flat_map(|g| g.data_points)
            .map(|p| PricingDataPoint {
                start: p.start,
                country: p.country,
                pricing_type: p.pricing_type,
                pricing_category: p.pricing_category,
                volume: p.volume.max(0),
                cost_micros: p.cost.as_ref().and_then(parse_cost_micros),
            })
            .collect())
    }

    /// Enables Meta's per-template analytics on the WABA (`POST
    /// /{waba_id}?is_enabled_for_insights=true`). **Permanent**: Meta cannot
    /// turn it off once confirmed; call only after explicit user consent.
    pub async fn enable_template_analytics(&self, token: &str, waba_id: &str) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            success: Option<bool>,
        }
        let answer: Answer = self
            .send(
                Method::POST,
                token,
                waba_id,
                &[("is_enabled_for_insights", "true")],
            )
            .await?;
        if answer.success == Some(false) {
            return Err(Error::Decode(
                "is_enabled_for_insights answered success=false".into(),
            ));
        }
        Ok(())
    }

    /// Per-template daily sent/delivered volume (`GET
    /// /{waba_id}/template_analytics`). Meta accepts at most 10 Template ids
    /// per call; the caller batches.
    pub async fn template_analytics(
        &self,
        token: &str,
        waba_id: &str,
        template_ids: &[String],
        start: i64,
        end: i64,
    ) -> Result<Vec<TemplateAnalyticsPoint>, Error> {
        if template_ids.is_empty() || template_ids.len() > 10 {
            return Err(Error::Decode(
                "template_analytics needs 1 to 10 template_ids".into(),
            ));
        }
        let ids = serde_json::to_string(template_ids)
            .map_err(|e| Error::Decode(format!("bad template ids: {e}")))?;
        let start_s = start.to_string();
        let end_s = end.to_string();
        let query = [
            ("start", start_s.as_str()),
            ("end", end_s.as_str()),
            ("granularity", "DAILY"),
            ("metric_types", "SENT,DELIVERED"),
            ("template_ids", ids.as_str()),
        ];
        let raw: serde_json::Value = self
            .get(token, &format!("{waba_id}/template_analytics"), &query)
            .await?;
        parse_template_analytics(&raw)
    }

    /// Subscribes the Meta app that owns `token` to the WABA's webhooks
    /// (`POST /{waba_id}/subscribed_apps`). Idempotent on Meta's side.
    pub async fn subscribe_app(&self, token: &str, waba_id: &str) -> Result<(), Error> {
        let answer: Success = self
            .send(
                Method::POST,
                token,
                &format!("{waba_id}/subscribed_apps"),
                &[],
            )
            .await?;
        if answer.success {
            Ok(())
        } else {
            Err(Error::Decode(
                "subscribed_apps answered success=false".into(),
            ))
        }
    }

    /// Checks that `app_secret` belongs to `app_id`: Meta accepts
    /// `app_id|app_secret` as an app access token (`GET /{app_id}`). A wrong
    /// pair is [`Error::InvalidToken`] (or `NotFound` for an unknown app).
    /// The secret travels in the `Authorization` header only.
    pub async fn check_app_secret(&self, app_id: &str, app_secret: &str) -> Result<(), Error> {
        let app_token = format!("{app_id}|{app_secret}");
        let _: serde_json::Value = self.get(&app_token, app_id, &[("fields", "id")]).await?;
        Ok(())
    }

    /// Embedded Signup (Tech Provider): exchanges the authorization `code`
    /// that `FB.login` returned for a business integration system user
    /// access token (`GET /oauth/access_token` with the product app's App ID
    /// and App Secret). Meta's codes are single use and short lived; an
    /// unknown, used or foreign code is [`Error::InvalidCode`], a wrong App
    /// Secret [`Error::InvalidToken`]. Meta wants the secret and the code as
    /// query values: errors never carry URLs and nothing here logs them.
    pub async fn exchange_code(
        &self,
        app_id: &str,
        app_secret: &str,
        code: &str,
    ) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct AccessToken {
            access_token: String,
        }
        let query = [
            ("client_id", app_id),
            ("client_secret", app_secret),
            ("code", code),
        ];
        let answer: Result<AccessToken, Error> = self
            .send_as(Method::GET, None, "oauth/access_token", &query)
            .await;
        match answer {
            Ok(a) if !a.access_token.is_empty() => Ok(a.access_token),
            Ok(_) => Err(Error::Decode("empty access_token".into())),
            Err(Error::Api { code: 100, .. } | Error::NotFound) => Err(Error::InvalidCode),
            Err(e) => Err(e),
        }
    }

    /// Follows cursor paging (`paging.cursors.after` while `paging.next` is
    /// set), at most [`MAX_PAGES`] pages.
    async fn get_all<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        fields: &str,
    ) -> Result<Vec<T>, Error> {
        let mut items = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut query = vec![("fields", fields), ("limit", PAGE_SIZE)];
            if let Some(cursor) = after.as_deref() {
                query.push(("after", cursor));
            }
            let page: Page<T> = self.get(token, path, &query).await?;
            items.extend(page.data);
            after = page
                .paging
                .filter(|p| p.next.is_some())
                .and_then(|p| p.cursors)
                .and_then(|c| c.after);
            if after.is_none() {
                return Ok(items);
            }
        }
        tracing::warn!(
            pages = MAX_PAGES,
            "Graph API paging stopped at the page limit"
        );
        Ok(items)
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> Result<Url, Error> {
        let mut url = Url::parse(&format!(
            "{}/{}",
            self.base_url,
            path.trim_start_matches('/')
        ))
        .map_err(|e| Error::Decode(format!("bad Graph URL: {e}")))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        Ok(url)
    }

    async fn get<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        self.send(Method::GET, token, path, query).await
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        token: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        self.send_as(method, Some(token), path, query).await
    }

    /// One call with retries for throttled and transient answers (only
    /// idempotent calls go through here). `token` = bearer, if any.
    async fn send_as<T: DeserializeOwned>(
        &self,
        method: Method,
        token: Option<&str>,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Error> {
        let url = self.url(path, query)?;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut request = self.http.request(method.clone(), url.clone());
            if let Some(token) = token {
                request = request.bearer_auth(token);
            }
            let response = match request.send().await {
                Ok(r) => r,
                Err(e) => {
                    let retryable = e.is_timeout() || e.is_connect();
                    let message = e.without_url().to_string();
                    if retryable && let Some(wait) = self.retry.next_wait(attempt, None) {
                        tracing::warn!(attempt, "Graph API request failed, retrying");
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Err(Error::Unavailable(message));
                }
            };
            let status = response.status().as_u16();
            let header = |name: &str| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let hint = wait_hint(
                header("retry-after").as_deref(),
                header("x-business-use-case-usage").as_deref(),
            );
            let body = response
                .bytes()
                .await
                .map_err(|e| Error::Unavailable(e.without_url().to_string()))?;
            if (200..300).contains(&status) {
                return serde_json::from_slice(&body).map_err(|e| Error::Decode(e.to_string()));
            }
            let error = parse_error(&body);
            let class = classify(status, error.as_ref());
            let error = error.unwrap_or_default();
            match class {
                Class::Throttled | Class::Transient => {
                    if let Some(wait) = self.retry.next_wait(attempt, hint) {
                        tracing::warn!(
                            attempt,
                            status,
                            code = error.code,
                            "Graph API throttled or busy, retrying"
                        );
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Err(if class == Class::Throttled {
                        Error::RateLimited { retry_after: hint }
                    } else {
                        Error::Unavailable(format!("HTTP {status}, code {}", error.code))
                    });
                }
                Class::InvalidToken => return Err(Error::InvalidToken),
                Class::PermissionDenied => {
                    return Err(Error::PermissionDenied { code: error.code });
                }
                Class::NotFound => return Err(Error::NotFound),
                Class::Other => {
                    return Err(Error::Api {
                        status,
                        code: error.code,
                        message: error.message,
                    });
                }
            }
        }
    }
}

fn json_int(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn parse_template_analytics(raw: &serde_json::Value) -> Result<Vec<TemplateAnalyticsPoint>, Error> {
    let data = raw
        .get("data")
        .or_else(|| raw.pointer("/template_analytics/data"))
        .and_then(serde_json::Value::as_array);
    let Some(data) = data else {
        return Err(Error::Decode("template_analytics without data".into()));
    };
    let mut out = Vec::new();
    for item in data {
        // Grouped answer: `{template_id, data_points: [...]}`.
        if let Some(points) = item
            .get("data_points")
            .and_then(serde_json::Value::as_array)
        {
            let group_id = item.get("template_id").and_then(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .or_else(|| json_int(v).map(|n| n.to_string()))
            });
            for p in points {
                let template_id = p
                    .get("template_id")
                    .and_then(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .or_else(|| json_int(v).map(|n| n.to_string()))
                    })
                    .or_else(|| group_id.clone());
                let Some(template_id) = template_id else {
                    continue;
                };
                let start = p.get("start").and_then(json_int);
                let Some(start) = start else { continue };
                out.push(TemplateAnalyticsPoint {
                    template_id,
                    start,
                    sent: p.get("sent").and_then(json_int).unwrap_or(0),
                    delivered: p.get("delivered").and_then(json_int).unwrap_or(0),
                });
            }
            continue;
        }
        // Flat answer: one data point per entry.
        let template_id = item.get("template_id").and_then(|v| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| json_int(v).map(|n| n.to_string()))
        });
        let start = item.get("start").and_then(json_int);
        if let (Some(template_id), Some(start)) = (template_id, start) {
            out.push(TemplateAnalyticsPoint {
                template_id,
                start,
                sent: item.get("sent").and_then(json_int).unwrap_or(0),
                delivered: item.get("delivered").and_then(json_int).unwrap_or(0),
            });
        }
    }
    Ok(out)
}

/// Meta's `cost` (number or decimal string, account currency) as micros.
fn parse_cost_micros(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(n) => parse_decimal_micros(&n.to_string()),
        serde_json::Value::String(s) => parse_decimal_micros(s),
        _ => None,
    }
}

fn parse_decimal_micros(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (sign, s) = match s.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1i64, s),
    };
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || whole.len() > 12 || !digits(whole) || !digits(frac) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let mut micros_digits: Vec<u8> = frac.bytes().take(6).collect();
    while micros_digits.len() < 6 {
        micros_digits.push(b'0');
    }
    let mut frac_micros: i64 = std::str::from_utf8(&micros_digits).ok()?.parse().ok()?;
    if frac.as_bytes().get(6).is_some_and(|b| *b >= b'5') {
        frac_micros += 1;
    }
    Some(sign * (whole * 1_000_000 + frac_micros))
}
