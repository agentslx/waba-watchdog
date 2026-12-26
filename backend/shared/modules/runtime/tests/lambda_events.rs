//! One Lambda receives HTTP (API Gateway / Function URL) and SNS events:
//! the dispatcher sends each kind to the router or to the event handler.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::routing::get;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, sns_event};
use serde_json::{Value, json};

#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<Envelope>>,
    fail: bool,
}

#[async_trait]
impl EventHandler for Recorder {
    async fn handle(&self, envelope: Envelope) -> Result<(), HandlerError> {
        self.seen.lock().unwrap().push(envelope);
        if self.fail {
            return Err("cannot handle".into());
        }
        Ok(())
    }
}

fn router() -> Router {
    Router::new().route("/ping", get(|| async { "pong" }))
}

fn envelope(i: i64) -> Envelope {
    Envelope::new(
        "observation.message_status",
        1,
        i,
        &json!({ "wamid": "wamid.X" }),
    )
    .unwrap()
    .workspace("ws-1")
}

/// API Gateway HTTP API (v2) / Function URL event for `GET /ping`.
fn http_event() -> Value {
    json!({
        "version": "2.0",
        "routeKey": "$default",
        "rawPath": "/ping",
        "rawQueryString": "",
        "headers": { "host": "example.test" },
        "requestContext": {
            "accountId": "000000000000",
            "apiId": "api",
            "domainName": "example.test",
            "domainPrefix": "example",
            "http": {
                "method": "GET",
                "path": "/ping",
                "protocol": "HTTP/1.1",
                "sourceIp": "127.0.0.1",
                "userAgent": "test"
            },
            "requestId": "r-1",
            "routeKey": "$default",
            "stage": "$default",
            "time": "01/Jan/2026:00:00:00 +0000",
            "timeEpoch": 0
        },
        "isBase64Encoded": false
    })
}

#[tokio::test]
async fn sns_records_go_to_the_event_handler_as_envelopes() {
    let recorder = Arc::new(Recorder::default());
    let app = App::new("t", router()).on_events(recorder.clone());
    let sent = [envelope(1), envelope(2)];

    invoke_lambda(&app, sns_event(&sent)).await.unwrap();

    assert_eq!(*recorder.seen.lock().unwrap(), sent);
}

#[tokio::test]
async fn http_events_still_reach_the_router() {
    let recorder = Arc::new(Recorder::default());
    let app = App::new("t", router()).on_events(recorder.clone());

    let response = invoke_lambda(&app, http_event()).await.unwrap();

    assert_eq!(response["statusCode"], 200);
    assert_eq!(response["body"], "pong");
    assert!(recorder.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn handler_error_fails_the_invocation_so_sns_retries() {
    let recorder = Arc::new(Recorder {
        fail: true,
        ..Default::default()
    });
    let app = App::new("t", router()).on_events(recorder);

    assert!(
        invoke_lambda(&app, sns_event(&[envelope(1)]))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn sns_message_that_is_not_an_envelope_fails_the_invocation() {
    let recorder = Arc::new(Recorder::default());
    let app = App::new("t", router()).on_events(recorder.clone());
    let mut event = sns_event(&[envelope(1)]);
    event["Records"][0]["Sns"]["Message"] = json!("not json");

    assert!(invoke_lambda(&app, event).await.is_err());
    assert!(recorder.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn sns_event_without_a_handler_fails() {
    let app = App::new("t", router());

    assert!(
        invoke_lambda(&app, sns_event(&[envelope(1)]))
            .await
            .is_err()
    );
}
