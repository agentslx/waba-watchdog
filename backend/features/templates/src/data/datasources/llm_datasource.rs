//! The AI Lint model call: Rig used directly (ADR-0007), the OpenAI
//! Chat Completions API of any compatible provider (base URL + key +
//! model from config). Temperature 0, a token cap, the answer's JSON
//! Schema as `response_format` (unless the provider lacks it) and a hard
//! timeout. Never logs the prompt, the answer or the key.

use std::time::Duration;

use async_trait::async_trait;
use rig_core::client::CompletionClient;
use rig_core::completion::{AssistantContent, CompletionModel as _, CompletionRequestBuilder};
use rig_core::message::Message;
use rig_core::providers::openai;

use crate::domain::repositories::{LlmReviewer, ReviewerError};
use crate::domain::usecases::llm_review::{ReviewPrompt, output_schema};

/// Provider settings (`Config` + the `llm_api_key` secret).
#[derive(Clone)]
pub struct LlmSettings {
    /// OpenAI-compatible API base, e.g. `https://api.openai.com/v1`.
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    /// Send the JSON Schema as `response_format` (`json_schema`). Off for
    /// providers that reject it; the prompt still asks for the same JSON.
    pub json_schema: bool,
    /// Whole model call, connect to last byte.
    pub timeout: Duration,
    pub max_tokens: u64,
}

impl std::fmt::Debug for LlmSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmSettings")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .field("json_schema", &self.json_schema)
            .field("timeout", &self.timeout)
            .field("max_tokens", &self.max_tokens)
            .finish()
    }
}

pub struct RigReviewer {
    model: openai::completion::CompletionModel<infra_http::Client>,
    json_schema: bool,
    timeout: Duration,
    max_tokens: u64,
}

impl RigReviewer {
    /// `http`: the shared client, built with a timeout above
    /// `settings.timeout` (`infra_http::client`).
    pub fn new(settings: &LlmSettings, http: infra_http::Client) -> Result<Self, String> {
        let client = openai::Client::builder()
            .api_key(settings.api_key.as_str())
            .base_url(settings.base_url.trim_end_matches('/'))
            .http_client(http)
            .build()
            .map_err(|e| format!("llm client: {e}"))?
            .completions_api();
        Ok(RigReviewer {
            model: client.completion_model(settings.model.clone()),
            json_schema: settings.json_schema,
            timeout: settings.timeout,
            max_tokens: settings.max_tokens,
        })
    }
}

#[async_trait]
impl LlmReviewer for RigReviewer {
    async fn review(&self, prompt: &ReviewPrompt) -> Result<String, ReviewerError> {
        let mut request: CompletionRequestBuilder<_> = self
            .model
            .completion_request(Message::user(prompt.user.clone()))
            .preamble(prompt.system.clone())
            .temperature(0.0)
            .max_tokens(self.max_tokens);
        if self.json_schema {
            let schema = rig_core::schemars::Schema::try_from(output_schema())
                .map_err(|_| ReviewerError::Provider("invalid output schema".to_owned()))?;
            request = request.output_schema(schema);
        }
        let response = tokio::time::timeout(self.timeout, request.send())
            .await
            .map_err(|_| ReviewerError::Timeout)?
            .map_err(|e| ReviewerError::Provider(error_kind(&e).to_owned()))?;
        let text: String = response
            .choice
            .iter()
            .filter_map(|c| match c {
                AssistantContent::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect();
        Ok(text)
    }
}

/// A coarse error kind: provider error texts can echo request parts.
fn error_kind(e: &rig_core::completion::CompletionError) -> &'static str {
    use rig_core::completion::CompletionError as E;
    match e {
        E::HttpError(_) => "http",
        E::JsonError(_) => "json",
        E::UrlError(_) => "url",
        E::RequestError(_) => "request",
        E::ResponseError(_) => "response",
        E::ProviderError(_) => "provider",
        _ => "other",
    }
}
