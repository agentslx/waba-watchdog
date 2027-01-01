//! Frankfurter client (ECB daily rates, no API key): one GET per day.

use std::collections::BTreeMap;

use async_trait::async_trait;
use infra_http::Client;
use reqwest::Url;
use serde::Deserialize;
use serde_json::Value;

use crate::{BASE, DailyRates, Error, FxRates};

/// Production base URL (`FX_BASE_URL` overrides it, e.g. a fake server).
pub const DEFAULT_BASE_URL: &str = "https://api.frankfurter.app";

#[derive(Clone)]
pub struct Frankfurter {
    http: Client,
    base_url: String,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    base: Option<String>,
    rates: BTreeMap<String, Value>,
}

impl Frankfurter {
    pub fn new(http: Client, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    fn url(&self, date: &str) -> Result<Url, Error> {
        if !valid_date(date) {
            return Err(Error::Decode(format!("invalid FX date: {date}")));
        }
        let mut url = Url::parse(&format!("{}/{}", self.base_url, date))
            .map_err(|e| Error::Decode(format!("bad FX URL: {e}")))?;
        url.query_pairs_mut().append_pair("from", BASE);
        Ok(url)
    }
}

fn valid_date(s: &str) -> bool {
    s.len() == 10
        && s.as_bytes()[4] == b'-'
        && s.as_bytes()[7] == b'-'
        && s.bytes()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

fn rate_string(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) => {
            let s = n.to_string();
            (s.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0)).then_some(s)
        }
        Value::String(s) => {
            let s = s.trim();
            (s.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0)).then(|| s.to_owned())
        }
        _ => None,
    }
}

#[async_trait]
impl FxRates for Frankfurter {
    async fn daily(&self, date: &str) -> Result<DailyRates, Error> {
        let url = self.url(date)?;
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| Error::Unavailable(e.without_url().to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|e| Error::Unavailable(e.without_url().to_string()))?;
        if !(200..300).contains(&status) {
            return Err(Error::Unavailable(format!("HTTP {status}")));
        }
        let answer: Answer =
            serde_json::from_slice(&body).map_err(|e| Error::Decode(e.to_string()))?;
        if answer
            .base
            .as_deref()
            .is_some_and(|base| !base.eq_ignore_ascii_case(BASE))
        {
            return Err(Error::Decode("base is not EUR".into()));
        }
        let day = answer.date.unwrap_or_else(|| date.to_owned());
        if !valid_date(&day) {
            return Err(Error::Decode(format!("invalid answer date: {day}")));
        }
        if answer.rates.is_empty() {
            return Err(Error::Decode("empty rates".into()));
        }
        let mut rates = BTreeMap::new();
        for (code, value) in answer.rates {
            let code = code.trim().to_ascii_uppercase();
            if code.is_empty() {
                return Err(Error::Decode("empty currency code".into()));
            }
            let rate =
                rate_string(&value).ok_or_else(|| Error::Decode(format!("bad rate for {code}")))?;
            rates.insert(code, rate);
        }
        Ok(DailyRates { date: day, rates })
    }
}
