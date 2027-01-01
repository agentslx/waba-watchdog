//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles). Tests build `Infra` directly
//! (`Db::memory()`, `FakeTokenVerifier`, `FakeClock`, `MemoryBus`, a
//! wiremock model).
//!
//! Env:
//! - `AUTH_MODE` (`jwt` default | `dev`), `AUTH_ISSUER`, `AUTH_AUDIENCE`,
//!   secret `auth_verification_keys`, `APP_ENV`: see `infra_auth::from_env`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig` (the
//!   same table as `workspace`: the caller's Workspace comes from its
//!   Member rows).
//! - `EVENT_BUS_TOPIC_ARN`: SNS topic for the AI Lint review and AI appeal
//!   text jobs and usage reports; unset: in-memory bus, the jobs run in
//!   this process.
//! - AI Lint model (ADR-0007, any OpenAI-compatible Chat Completions API):
//!   `LLM_BASE_URL` (unset = AI Lint unavailable, rule Lint still works),
//!   `LLM_MODEL` (default [`DEFAULT_LLM_MODEL`]), secret `llm_api_key`
//!   (env `LLM_API_KEY` locally), `LLM_JSON_SCHEMA` (`true` default:
//!   send the answer's JSON Schema as `response_format`; `false` for
//!   providers that reject it), `LLM_TIMEOUT_SECS` (default 40, at most
//!   50: the Lambda has 60 s), `LLM_MAX_TOKENS` (default 2000).
//! - `META_GRAPH_URL`: Graph API base URL with version (default
//!   `infra_meta_graph::DEFAULT_BASE_URL`); template analytics (ticket 38).
//!   Secret `cipher_master_keys` opens stored Meta tokens.

use std::sync::Arc;
use std::time::Duration;

use infra_db::DbConfig;
use infra_event_bus::{Envelope, EventBus, EventHandler, Filter, HandlerError, MemoryBus};
use shared_entities::appeal_pack::event_types::APPEAL_DRAFT_REQUESTED;
use shared_entities::lint::event_types::LINT_REVIEW_REQUESTED;

use crate::Infra;
use crate::data::datasources::llm_datasource::LlmSettings;

/// A cheap model with JSON Schema output on Google's OpenAI-compatible
/// endpoint (`https://generativelanguage.googleapis.com/v1beta/openai`).
pub const DEFAULT_LLM_MODEL: &str = "gemini-2.5-flash-lite";
const DEFAULT_TIMEOUT_SECS: u64 = 40;
const MAX_TIMEOUT_SECS: u64 = 50;
const DEFAULT_MAX_TOKENS: u64 = 2000;

/// Model settings without the key (read from secrets in `from_config`).
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub json_schema: bool,
    pub timeout: Duration,
    pub max_tokens: u64,
}

pub struct Config {
    pub db: DbConfig,
    pub event_bus_topic_arn: Option<String>,
    pub llm: Option<LlmConfig>,
    pub meta_graph_url: String,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

impl LlmConfig {
    fn from_env() -> Result<Option<Self>, String> {
        let Some(base_url) = env("LLM_BASE_URL") else {
            return Ok(None);
        };
        let local = ["http://localhost", "http://127.0.0.1"]
            .iter()
            .any(|p| base_url.starts_with(p));
        if !base_url.starts_with("https://") && !local {
            return Err("LLM_BASE_URL must be an https:// URL".into());
        }
        let number = |name: &str, default: u64| -> Result<u64, String> {
            env(name).map_or(Ok(default), |v| {
                v.parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or(format!("{name} must be a positive number"))
            })
        };
        let timeout = number("LLM_TIMEOUT_SECS", DEFAULT_TIMEOUT_SECS)?;
        if timeout > MAX_TIMEOUT_SECS {
            return Err(format!("LLM_TIMEOUT_SECS is at most {MAX_TIMEOUT_SECS}"));
        }
        let json_schema = match env("LLM_JSON_SCHEMA").as_deref() {
            None | Some("true") => true,
            Some("false") => false,
            Some(_) => return Err("LLM_JSON_SCHEMA must be true or false".into()),
        };
        Ok(Some(LlmConfig {
            base_url,
            model: env("LLM_MODEL").unwrap_or_else(|| DEFAULT_LLM_MODEL.to_owned()),
            json_schema,
            timeout: Duration::from_secs(timeout),
            max_tokens: number("LLM_MAX_TOKENS", DEFAULT_MAX_TOKENS)?,
        }))
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let meta_graph_url = env("META_GRAPH_URL")
            .map(|v| v.trim_end_matches('/').to_owned())
            .unwrap_or_else(|| infra_meta_graph::DEFAULT_BASE_URL.to_owned());
        if !meta_graph_url.starts_with("https://")
            && !meta_graph_url.starts_with("http://localhost")
            && !meta_graph_url.starts_with("http://127.0.0.1")
        {
            return Err("META_GRAPH_URL must be https (http only for localhost)".into());
        }
        Ok(Config {
            db: DbConfig::from_env()?,
            event_bus_topic_arn: env("EVENT_BUS_TOPIC_ARN"),
            llm: LlmConfig::from_env()?,
            meta_graph_url,
        })
    }
}

/// Local only: runs the review job in the background, like SNS would, so
/// the Lint request returns before the model answers.
struct Background(Arc<dyn EventHandler>);

#[async_trait::async_trait]
impl EventHandler for Background {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {
        let handler = self.0.clone();
        tokio::spawn(async move {
            if let Err(err) = handler.handle(e).await {
                tracing::error!(error = %err, "local AI Lint job failed");
            }
        });
        Ok(())
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let memory = MemoryBus::new();
        let bus: Arc<dyn EventBus> = match &config.event_bus_topic_arn {
            Some(arn) => Arc::new(infra_event_bus::sns::SnsBus::from_env(arn).await),
            None => Arc::new(memory.clone()),
        };
        let llm = match &config.llm {
            None => None,
            Some(c) => {
                let secrets = infra_secrets::from_env().await;
                let api_key = secrets.get(infra_secrets::names::LLM_API_KEY).await?;
                Some(LlmSettings {
                    base_url: c.base_url.clone(),
                    model: c.model.clone(),
                    api_key,
                    json_schema: c.json_schema,
                    timeout: c.timeout,
                    max_tokens: c.max_tokens,
                })
            }
        };
        // The client's own limit sits above the call timeout, so a slow
        // model ends as `timed_out`, not as a transport error.
        let http_timeout = config
            .llm
            .as_ref()
            .map_or(infra_http::DEFAULT_TIMEOUT, |c| {
                c.timeout + Duration::from_secs(5)
            });
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let db = config.db.connect().await?;
        let graph = infra_meta_graph::GraphClient::new(
            infra_http::client(infra_http::DEFAULT_TIMEOUT),
            &config.meta_graph_url,
        );
        let infra = Infra {
            flags: Arc::new(infra_flags::Flags::new(
                db.clone(),
                shared_entities::flag_catalog::CATALOG,
            )),
            db,
            verifier: infra_auth::from_env().await?,
            clock: Arc::new(infra_clock::SystemClock),
            bus,
            llm,
            http: infra_http::client(http_timeout),
            graph,
            cipher: Arc::new(infra_cipher::Keyring::parse(&keys)?),
        };
        if config.event_bus_topic_arn.is_none() {
            memory.subscribe(
                Filter::event_types([LINT_REVIEW_REQUESTED, APPEAL_DRAFT_REQUESTED]),
                Arc::new(Background(crate::events(&infra))),
            );
        }
        Ok(infra)
    }
}
