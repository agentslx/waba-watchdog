//! Event bus between domain Lambdas (ADR-0003: one SNS topic, filter
//! policies on message attributes, push to Lambda subscriptions).
//!
//! Every event travels as an [`Envelope`] serialized as JSON (the SNS message
//! body). Filter attributes ([`attributes`]) are copied from the envelope so
//! a subscription can filter on `event_type`, `workspace_id`, ... without
//! reading the body.
//!
//! Impls (cargo features):
//! - `memory` (default): [`MemoryBus`]. Records published events (tests),
//!   and calls in-process subscribers (local dev, Seam-1 wiring).
//! - `sns`: [`sns::SnsBus`], one `Publish` per event.
//!
//! Receiving: a feature implements [`EventHandler`] and registers it with
//! `infra_runtime::App::on_events` (Lambda SNS events) or
//! [`MemoryBus::subscribe`] (in process).

#[cfg(feature = "memory")]
mod memory;
#[cfg(feature = "sns")]
pub mod sns;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[cfg(feature = "memory")]
pub use memory::MemoryBus;

/// SNS message size limit (256 KiB). Both impls reject bigger envelopes.
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;

/// Names of the filter attributes set on every published message.
pub mod attributes {
    pub const EVENT_TYPE: &str = "event_type";
    pub const EVENT_VERSION: &str = "event_version";
    pub const WORKSPACE_ID: &str = "workspace_id";
    pub const CONNECTION_ID: &str = "connection_id";
}

/// One event on the bus. `payload` is the typed event body as JSON; read it
/// with [`Envelope::decode`] after matching `event_type` + `version`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Unique per event. Stable ids (e.g. derived from a natural key) let
    /// consumers drop SNS redeliveries.
    pub id: String,
    #[serde(rename = "type")]
    pub event_type: String,
    /// Schema version of `payload` for this `event_type`.
    pub version: u32,
    /// Unix seconds when the fact happened (not when it was published).
    pub occurred_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub payload: serde_json::Value,
}

/// One message attribute (SNS `DataType` is `String` or `Number`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    pub name: &'static str,
    pub data_type: &'static str,
    pub value: String,
}

impl Envelope {
    /// New unscoped envelope with a random (v4) id.
    pub fn new(
        event_type: impl Into<String>,
        version: u32,
        occurred_at: i64,
        payload: &impl Serialize,
    ) -> Result<Self, Error> {
        Ok(Self {
            id: uuid::Uuid::new_v4().to_string(),
            event_type: event_type.into(),
            version,
            occurred_at,
            workspace_id: None,
            connection_id: None,
            payload: serde_json::to_value(payload).map_err(|e| Error::Serde(e.to_string()))?,
        })
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    pub fn workspace(mut self, workspace_id: impl Into<String>) -> Self {
        self.workspace_id = Some(workspace_id.into());
        self
    }

    pub fn connection(mut self, connection_id: impl Into<String>) -> Self {
        self.connection_id = Some(connection_id.into());
        self
    }

    /// The payload as `T`.
    pub fn decode<T: DeserializeOwned>(&self) -> Result<T, Error> {
        T::deserialize(&self.payload).map_err(|e| Error::Serde(e.to_string()))
    }

    /// Wire form (SNS message body).
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("envelope serializes")
    }

    pub fn from_json(json: &str) -> Result<Self, Error> {
        serde_json::from_str(json).map_err(|e| Error::Serde(e.to_string()))
    }

    /// Filter attributes: type, version, and scope ids when present.
    pub fn attributes(&self) -> Vec<Attribute> {
        let mut out = vec![
            Attribute {
                name: attributes::EVENT_TYPE,
                data_type: "String",
                value: self.event_type.clone(),
            },
            Attribute {
                name: attributes::EVENT_VERSION,
                data_type: "Number",
                value: self.version.to_string(),
            },
        ];
        let scoped = [
            (attributes::WORKSPACE_ID, &self.workspace_id),
            (attributes::CONNECTION_ID, &self.connection_id),
        ];
        for (name, value) in scoped {
            if let Some(value) = value.as_ref().filter(|v| !v.is_empty()) {
                out.push(Attribute {
                    name,
                    data_type: "String",
                    value: value.clone(),
                });
            }
        }
        out
    }

    /// Serialized body. Body plus message attributes (names, types, values,
    /// as SNS counts them) must fit in [`MAX_MESSAGE_BYTES`].
    pub fn checked_json(&self) -> Result<String, Error> {
        let json = self.to_json();
        let attributes: usize = self
            .attributes()
            .iter()
            .map(|a| a.name.len() + a.data_type.len() + a.value.len())
            .sum();
        let size = json.len() + attributes;
        if size > MAX_MESSAGE_BYTES {
            return Err(Error::TooLarge(size));
        }
        Ok(json)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("event serialization: {0}")]
    Serde(String),
    #[error("event too large: {0} bytes (max {MAX_MESSAGE_BYTES})")]
    TooLarge(usize),
    /// Transport failure (retryable from the publisher's view).
    #[error("event bus backend: {0}")]
    Backend(String),
}

#[async_trait]
pub trait EventBus: Send + Sync {
    /// Publishes one event. `Ok` means the bus accepted it (at-least-once
    /// delivery to subscribers from there on).
    async fn publish(&self, envelope: &Envelope) -> Result<(), Error>;
}

/// Error a handler returns to get the event redelivered (SNS -> Lambda
/// async retries, then the DLQ).
pub type HandlerError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Receives events. Must be idempotent: delivery is at least once.
#[async_trait]
pub trait EventHandler: Send + Sync {
    async fn handle(&self, envelope: Envelope) -> Result<(), HandlerError>;
}

/// Which events a subscriber gets (the in-process twin of an SNS filter
/// policy on `event_type`).
#[derive(Debug, Clone, Default)]
pub struct Filter {
    event_types: Option<Vec<String>>,
}

impl Filter {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn event_types<I, S>(types: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            event_types: Some(types.into_iter().map(Into::into).collect()),
        }
    }

    pub fn matches(&self, envelope: &Envelope) -> bool {
        self.event_types
            .as_ref()
            .is_none_or(|types| types.contains(&envelope.event_type))
    }
}
