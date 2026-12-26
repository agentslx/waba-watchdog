//! Seam-1 test helpers: send a request through a feature's `Router` in memory
//! (no socket, no Lambda) and read the response back; run one raw Lambda
//! event through an [`App`]'s Lambda dispatcher.

use axum::Router;
use infra_event_bus::Envelope;
use serde_json::{Value, json};

use crate::{App, Error};

/// A schedule invocation as EventBridge Scheduler sends it (target input).
pub fn schedule_event(name: &str) -> Value {
    json!({ "schedule": name })
}

/// Runs one Lambda invocation payload (HTTP, SNS or schedule event JSON) through the
/// same dispatcher `App::run` uses on Lambda when an event handler is set.
pub async fn invoke_lambda(app: &App, payload: Value) -> Result<Value, Error> {
    crate::lambda::dispatch(
        app.traced_router(),
        app.events.clone(),
        app.schedule.clone(),
        payload,
        Default::default(),
    )
    .await
}

/// A Lambda SNS event as AWS sends it, one record per envelope (SNS sends
/// exactly one; more are accepted). Message attributes are the envelope's.
pub fn sns_event(envelopes: &[Envelope]) -> Value {
    let records: Vec<Value> = envelopes
        .iter()
        .map(|e| {
            let attributes: serde_json::Map<String, Value> = e
                .attributes()
                .into_iter()
                .map(|a| {
                    (
                        a.name.to_owned(),
                        json!({ "Type": a.data_type, "Value": a.value }),
                    )
                })
                .collect();
            json!({
                "EventVersion": "1.0",
                "EventSubscriptionArn": "arn:aws:sns:us-east-1:000000000000:events:sub",
                "EventSource": "aws:sns",
                "Sns": {
                    "Type": "Notification",
                    "MessageId": format!("sns-{}", e.id),
                    "TopicArn": "arn:aws:sns:us-east-1:000000000000:events",
                    "Message": e.to_json(),
                    "Timestamp": "2026-01-01T00:00:00.000Z",
                    "MessageAttributes": attributes,
                }
            })
        })
        .collect();
    json!({ "Records": records })
}
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// A fully read response.
#[derive(Debug)]
pub struct TestResponse {
    pub status: StatusCode,
    pub body: String,
}

/// Sends any request through the router.
pub async fn send(router: Router, request: Request<Body>) -> TestResponse {
    let response = router.oneshot(request).await.expect("router is infallible");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("read response body")
        .to_bytes();
    TestResponse {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Sends `GET <uri>` through the router.
pub async fn get(router: Router, uri: &str) -> TestResponse {
    let request = Request::get(uri)
        .body(Body::empty())
        .expect("valid request");
    send(router, request).await
}
