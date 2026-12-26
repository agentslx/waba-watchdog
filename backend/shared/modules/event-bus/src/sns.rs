//! AWS SNS impl: one `Publish` per envelope to one topic. Body = envelope
//! JSON; message attributes = [`Envelope::attributes`] for filter policies.

use async_trait::async_trait;
use aws_sdk_sns::Client;
use aws_sdk_sns::error::DisplayErrorContext;
use aws_sdk_sns::types::MessageAttributeValue;

use crate::{Envelope, Error, EventBus};

pub struct SnsBus {
    client: Client,
    topic_arn: String,
}

impl SnsBus {
    pub fn new(client: Client, topic_arn: impl Into<String>) -> Self {
        Self {
            client,
            topic_arn: topic_arn.into(),
        }
    }

    /// Client from the default AWS config chain (env, profile, Lambda role).
    pub async fn from_env(topic_arn: impl Into<String>) -> Self {
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        Self::new(Client::new(&config), topic_arn)
    }
}

#[async_trait]
impl EventBus for SnsBus {
    async fn publish(&self, envelope: &Envelope) -> Result<(), Error> {
        let body = envelope.checked_json()?;
        let mut request = self
            .client
            .publish()
            .topic_arn(&self.topic_arn)
            .message(body);
        for attribute in envelope.attributes() {
            let value = MessageAttributeValue::builder()
                .data_type(attribute.data_type)
                .string_value(attribute.value)
                .build()
                .map_err(|e| Error::Backend(e.to_string()))?;
            request = request.message_attributes(attribute.name, value);
        }
        request
            .send()
            .await
            .map_err(|e| Error::Backend(DisplayErrorContext(&e).to_string()))?;
        Ok(())
    }
}
