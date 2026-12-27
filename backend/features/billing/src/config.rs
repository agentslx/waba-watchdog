//! Runtime config, read from env in `main.rs`. Tests build it directly
//! (`Db::memory()`, `MemoryBus`, `FakeClock`, `FakeTokenVerifier`, wiremock
//! for the workspace API).
//!
//! Env:
//! - `AUTH_MODE`, `AUTH_ISSUER`, `AUTH_AUDIENCE`, secret
//!   `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_TABLE` / `DYNAMODB_ENDPOINT`: as in `workspace` (neither:
//!   in-memory, refused when `APP_ENV=prod`).
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for `entitlements.changed`; unset:
//!   in-memory bus.
//! - `WORKSPACE_API_URL`: base URL of the `workspace` API (default
//!   `http://localhost:8082`).
//! - Secret `checkout_binding_key` (env `CHECKOUT_BINDING_KEY`, or SSM):
//!   `<key>[,<older key>...]`, each 32+ chars; signs the checkout's
//!   `workspace_token` (`data::checkout_binding`). Required.
//! - `CORS_ALLOWED_ORIGINS`: comma separated app origins
//!   and admin portal origins (default `http://localhost:3000,http://localhost:5173`).
//! - `APP_URL`: app origin for the checkout success URL (default
//!   `http://localhost:3000`).
//! - `PAYMENTS_PROVIDER`: `paddle`, or `memory` (default; in-memory fake,
//!   refused when `APP_ENV=prod`). Paddle (docs/runbooks/paddle-setup.md):
//!   - `PADDLE_ENV`: `sandbox` (default) or `production` (API base URL).
//!   - `PADDLE_PRICE_IDS`: `starter_monthly=pri_..,starter_annual=pri_..,`
//!     `pro_*`, `agency_*`, `agency_extra_waba_*`, `agency_bulk_waba_*`
//!     (all ten).
//!   - `PADDLE_SIGNATURE_TOLERANCE_SECS`: default 300.
//!   - Secrets `paddle_api_key`, `paddle_webhook_secret` (env
//!     `PADDLE_API_KEY` / `PADDLE_WEBHOOK_SECRET`, or SSM).

use std::sync::Arc;

use infra_auth::SharedVerifier;
use infra_clock::{SharedClock, SystemClock};
use infra_db::Db;
use infra_event_bus::{EventBus, MemoryBus};
use infra_payments::paddle::{
    AgencyTiers, DEFAULT_TOLERANCE_SECS, LIVE_API, Paddle, PaddleConfig, PriceBook, SANDBOX_API,
};
use infra_payments::{MemoryPayments, PaymentProvider};

use crate::data::checkout_binding::HmacCheckoutBinding;
use crate::domain::entities::plan::{AGENCY_BULK_FROM, AGENCY_INCLUDED_WABAS};

pub struct Config {
    pub db: Db,
    pub verifier: SharedVerifier,
    pub bus: Arc<dyn EventBus>,
    pub clock: SharedClock,
    pub workspace_api_url: String,
    /// Signs and checks the checkout's `workspace_token`.
    pub checkout_binding: Arc<HmacCheckoutBinding>,
    pub cors_origins: Vec<String>,
    pub payments: Arc<dyn PaymentProvider>,
    /// App origin (no trailing slash).
    pub app_url: String,
}

/// Agency WABA tiers of the Plan catalog, for the Paddle quantities.
pub fn agency_tiers() -> AgencyTiers {
    AgencyTiers {
        included: AGENCY_INCLUDED_WABAS,
        bulk_from: AGENCY_BULK_FROM,
    }
}

async fn paddle(
    secrets: &dyn infra_secrets::Secrets,
    clock: SharedClock,
) -> Result<Arc<dyn PaymentProvider>, String> {
    let api_base = match std::env::var("PADDLE_ENV").as_deref() {
        Ok("production") => LIVE_API,
        Ok("sandbox") | Err(_) => SANDBOX_API,
        Ok(other) => {
            return Err(format!(
                "PADDLE_ENV must be sandbox or production, not {other}"
            ));
        }
    };
    let secret = |name: &'static str| async move {
        secrets
            .get(name)
            .await
            .map_err(|e| format!("Paddle secret {name}: {e}"))
    };
    let prices = PriceBook::parse(&std::env::var("PADDLE_PRICE_IDS").unwrap_or_default())
        .map_err(|e| format!("PADDLE_PRICE_IDS: {e}"))?;
    let tolerance_secs = match std::env::var("PADDLE_SIGNATURE_TOLERANCE_SECS") {
        Ok(v) => v
            .parse()
            .map_err(|_| "PADDLE_SIGNATURE_TOLERANCE_SECS must be seconds".to_owned())?,
        Err(_) => DEFAULT_TOLERANCE_SECS,
    };
    Ok(Arc::new(Paddle::new(PaddleConfig {
        api_base: api_base.to_owned(),
        api_key: secret(infra_secrets::names::PADDLE_API_KEY).await?,
        webhook_secret: secret(infra_secrets::names::PADDLE_WEBHOOK_SECRET).await?,
        prices,
        agency: agency_tiers(),
        tolerance_secs,
        clock,
    })))
}

fn prod() -> bool {
    matches!(
        std::env::var("APP_ENV").as_deref(),
        Ok("prod" | "production")
    )
}

impl Config {
    pub async fn from_env() -> Result<Self, String> {
        let verifier = infra_auth::from_env().await?;
        let table = std::env::var("DYNAMODB_TABLE").unwrap_or_else(|_| "waba-watchdog".to_owned());
        let db = if let Ok(endpoint) = std::env::var("DYNAMODB_ENDPOINT") {
            infra_db::dynamodb::local(&endpoint, &table)
                .await
                .map_err(|e| format!("DynamoDB Local: {e}"))?
        } else if std::env::var_os("DYNAMODB_TABLE").is_some() {
            infra_db::dynamodb::from_env(table).await
        } else {
            if prod() {
                return Err("DYNAMODB_TABLE is required when APP_ENV=prod".to_owned());
            }
            tracing::warn!("no DYNAMODB_TABLE / DYNAMODB_ENDPOINT: using in-memory store");
            Db::memory()
        };
        let bus: Arc<dyn EventBus> = match std::env::var("EVENT_BUS_TOPIC_ARN") {
            Ok(topic_arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(topic_arn).await),
            Err(_) => Arc::new(MemoryBus::new()),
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
        let workspace_api_url = std::env::var("WORKSPACE_API_URL")
            .unwrap_or_else(|_| "http://localhost:8082".to_owned());
        let cors_origins = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:3000,http://localhost:5173".to_owned())
            .split(',')
            .map(|o| o.trim().trim_end_matches('/').to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        let clock: SharedClock = Arc::new(SystemClock);
        let payments: Arc<dyn PaymentProvider> = match std::env::var("PAYMENTS_PROVIDER").as_deref()
        {
            Ok("paddle") => paddle(secrets.as_ref(), clock.clone()).await?,
            Ok("memory") | Err(_) => {
                if prod() {
                    return Err("PAYMENTS_PROVIDER=paddle is required when APP_ENV=prod".to_owned());
                }
                tracing::warn!("no PAYMENTS_PROVIDER=paddle: using the in-memory payments fake");
                Arc::new(MemoryPayments::new())
            }
            Ok(other) => return Err(format!("unknown PAYMENTS_PROVIDER {other}")),
        };
        let app_url = std::env::var("APP_URL")
            .unwrap_or_else(|_| "http://localhost:3000".to_owned())
            .trim_end_matches('/')
            .to_owned();
        Ok(Config {
            db,
            verifier,
            bus,
            clock,
            workspace_api_url,
            checkout_binding,
            cors_origins,
            payments,
            app_url,
        })
    }
}
