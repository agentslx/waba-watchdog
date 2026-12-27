//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles; reads secrets). Tests build `Infra`
//! directly (`Db::memory()`, `MemoryBus`, `FakeClock`, `FakeTokenVerifier`,
//! wiremock for the workspace API and Paddle).
//!
//! Env:
//! - `AUTH_MODE`, `AUTH_ISSUER`, `AUTH_AUDIENCE`, secret
//!   `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for `entitlements.changed`; unset:
//!   in-memory bus.
//! - `WORKSPACE_API_URL`: base URL of the `workspace` API (local default
//!   `http://localhost:8082`; required with `APP_ENV=prod` and on Lambda).
//! - Secret `checkout_binding_key` (env `CHECKOUT_BINDING_KEY`, or SSM):
//!   `<key>[,<older key>...]`, each 32+ chars; signs the checkout's
//!   `workspace_token` (`data::checkout_binding`). Required.
//! - `APP_URL`: app origin for the checkout success URL (local default
//!   `http://localhost:3000`; required with `APP_ENV=prod` and on Lambda).
//! - `PAYMENTS_PROVIDER`: `paddle`, or `memory` (default; in-memory fake,
//!   refused with `APP_ENV=prod` and on Lambda). Paddle (docs/runbooks/paddle-setup.md):
//!   - `PADDLE_ENV`: `sandbox` (default) or `production` (API base URL).
//!   - `PADDLE_PRICE_IDS`: `starter_monthly=pri_..,starter_annual=pri_..,`
//!     `pro_*`, `agency_*`, `agency_extra_project_*`, `agency_bulk_project_*`
//!     (all ten).
//!   - `PADDLE_SIGNATURE_TOLERANCE_SECS`: default 300.
//!   - Secrets `paddle_api_key`, `paddle_webhook_secret` (env
//!     `PADDLE_API_KEY` / `PADDLE_WEBHOOK_SECRET`, or SSM).

use std::sync::Arc;

use infra_clock::{SharedClock, SystemClock};
use infra_db::DbConfig;
use infra_event_bus::{EventBus, MemoryBus};
use infra_payments::paddle::{
    AgencyTiers, DEFAULT_TOLERANCE_SECS, LIVE_API, Paddle, PaddleConfig, PriceBook, SANDBOX_API,
};
use infra_payments::{MemoryPayments, PaymentProvider};

use crate::Infra;
use crate::data::checkout_binding::HmacCheckoutBinding;
use crate::domain::entities::plan::{AGENCY_BULK_FROM, AGENCY_INCLUDED_PROJECTS};

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
    pub workspace_api_url: String,
    /// App origin (no trailing slash).
    pub app_url: String,
    pub payments: PaymentsConfig,
}

pub enum PaymentsConfig {
    /// In-memory fake (local dev only).
    Memory,
    Paddle {
        api_base: String,
        prices: PriceBook,
        tolerance_secs: i64,
    },
}

/// Agency project tiers of the Plan catalog, for the Paddle quantities.
pub fn agency_tiers() -> AgencyTiers {
    AgencyTiers {
        included: AGENCY_INCLUDED_PROJECTS,
        bulk_from: AGENCY_BULK_FROM,
    }
}

fn paddle_from_env() -> Result<PaymentsConfig, String> {
    let api_base = match std::env::var("PADDLE_ENV").as_deref() {
        Ok("production") => LIVE_API,
        Ok("sandbox") | Err(_) => SANDBOX_API,
        Ok(other) => {
            return Err(format!(
                "PADDLE_ENV must be sandbox or production, not {other}"
            ));
        }
    };
    let prices = PriceBook::parse(&std::env::var("PADDLE_PRICE_IDS").unwrap_or_default())
        .map_err(|e| format!("PADDLE_PRICE_IDS: {e}"))?;
    let tolerance_secs = match std::env::var("PADDLE_SIGNATURE_TOLERANCE_SECS") {
        Ok(v) => v
            .parse()
            .map_err(|_| "PADDLE_SIGNATURE_TOLERANCE_SECS must be seconds".to_owned())?,
        Err(_) => DEFAULT_TOLERANCE_SECS,
    };
    Ok(PaymentsConfig::Paddle {
        api_base: api_base.to_owned(),
        prices,
        tolerance_secs,
    })
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let payments = match std::env::var("PAYMENTS_PROVIDER").as_deref() {
            Ok("paddle") => paddle_from_env()?,
            Ok("memory") | Err(_) => {
                if infra_env::deployed() {
                    return Err(
                        "PAYMENTS_PROVIDER=paddle is required with APP_ENV=prod and on Lambda"
                            .to_owned(),
                    );
                }
                PaymentsConfig::Memory
            }
            Ok(other) => return Err(format!("unknown PAYMENTS_PROVIDER {other}")),
        };
        Ok(Config {
            db: DbConfig::from_env()?,
            event_bus_topic_arn: std::env::var("EVENT_BUS_TOPIC_ARN").ok(),
            workspace_api_url: infra_env::local_default(
                "WORKSPACE_API_URL",
                "http://localhost:8082",
            )?,
            app_url: infra_env::local_default("APP_URL", "http://localhost:3000")?
                .trim_end_matches('/')
                .to_owned(),
            payments,
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let verifier = infra_auth::from_env().await?;
        let bus: Arc<dyn EventBus> = match &config.event_bus_topic_arn {
            Some(arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(arn).await),
            None => Arc::new(MemoryBus::new()),
        };
        let secrets = infra_secrets::from_env().await;
        let checkout_binding = Arc::new(
            HmacCheckoutBinding::parse(
                &secrets
                    .get(infra_secrets::names::CHECKOUT_BINDING_KEY)
                    .await
                    .map_err(|e| format!("checkout_binding_key: {e}"))?,
            )
            .map_err(|e| e.to_string())?,
        );
        let clock: SharedClock = Arc::new(SystemClock);
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let payments: Arc<dyn PaymentProvider> = match &config.payments {
            PaymentsConfig::Memory => {
                tracing::warn!("no PAYMENTS_PROVIDER=paddle: using the in-memory payments fake");
                Arc::new(MemoryPayments::new())
            }
            PaymentsConfig::Paddle {
                api_base,
                prices,
                tolerance_secs,
            } => {
                let secret = |name: &'static str| {
                    let secrets = secrets.clone();
                    async move {
                        secrets
                            .get(name)
                            .await
                            .map_err(|e| format!("Paddle secret {name}: {e}"))
                    }
                };
                Arc::new(Paddle::new(
                    PaddleConfig {
                        api_base: api_base.clone(),
                        api_key: secret(infra_secrets::names::PADDLE_API_KEY).await?,
                        webhook_secret: secret(infra_secrets::names::PADDLE_WEBHOOK_SECRET).await?,
                        prices: prices.clone(),
                        agency: agency_tiers(),
                        tolerance_secs: *tolerance_secs,
                        clock: clock.clone(),
                    },
                    http.clone(),
                ))
            }
        };
        Ok(Infra {
            db: config.db.connect().await?,
            verifier,
            bus,
            clock,
            http,
            workspace_api_url: config.workspace_api_url.clone(),
            checkout_binding,
            payments,
            app_url: config.app_url.clone(),
        })
    }
}
