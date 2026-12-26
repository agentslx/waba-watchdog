//! Lambda dispatcher for apps with an event handler: SNS events go to the
//! handler, everything else is an HTTP event for the router (same
//! conversion as `lambda_http::run`).

use std::sync::Arc;

use axum::Router;
use infra_event_bus::{Envelope, EventHandler};
use lambda_http::request::LambdaRequest;
use lambda_http::tower::ServiceExt;
use lambda_http::{Adapter, Context, LambdaEvent, service_fn};
use serde::Deserialize;
use serde_json::Value;

use crate::Error;

pub(crate) async fn run(router: Router, events: Arc<dyn EventHandler>) -> Result<(), Error> {
    let events = Some(events);
    lambda_http::lambda_runtime::run(service_fn(move |event: LambdaEvent<Value>| {
        let router = router.clone();
        let events = events.clone();
        async move { dispatch(router, events, event.payload, event.context).await }
    }))
    .await
}

/// One invocation. `Err` fails it (SNS async invoke: Lambda retries, then
/// the DLQ).
pub(crate) async fn dispatch(
    router: Router,
    events: Option<Arc<dyn EventHandler>>,
    payload: Value,
    context: Context,
) -> Result<Value, Error> {
    if is_sns(&payload) {
        let events = events.ok_or("SNS event but no event handler registered")?;
        let event: SnsEvent = serde_json::from_value(payload)?;
        for record in event.records {
            let envelope = Envelope::from_json(&record.sns.message).map_err(|e| {
                tracing::error!(sns_message_id = %record.sns.message_id, error = %e, "SNS message is not an envelope");
                e
            })?;
            let (event_type, event_id) = (envelope.event_type.clone(), envelope.id.clone());
            events.handle(envelope).await.map_err(|e| {
                tracing::error!(%event_type, %event_id, error = %e, "event handler failed");
                e
            })?;
        }
        return Ok(Value::Null);
    }
    let request: LambdaRequest = serde_json::from_value(payload)?;
    let response = Adapter::from(router)
        .oneshot(LambdaEvent::new(request, context))
        .await
        .map_err(|never| match never {})?;
    Ok(serde_json::to_value(response)?)
}

fn is_sns(payload: &Value) -> bool {
    payload["Records"][0]["EventSource"] == "aws:sns"
}

/// The part of the Lambda SNS event we read.
#[derive(Deserialize)]
struct SnsEvent {
    #[serde(rename = "Records")]
    records: Vec<SnsRecord>,
}

#[derive(Deserialize)]
struct SnsRecord {
    #[serde(rename = "Sns")]
    sns: SnsMessage,
}

#[derive(Deserialize)]
struct SnsMessage {
    #[serde(rename = "MessageId", default)]
    message_id: String,
    #[serde(rename = "Message")]
    message: String,
}
