//! Schedule events (EventBridge Scheduler / scheduled rules) reach the
//! schedule handler; HTTP and SNS keep their own paths.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::routing::get;
use infra_event_bus::{Envelope, EventHandler, HandlerError};
use infra_runtime::testing::{invoke_lambda, schedule_event, sns_event};
use infra_runtime::{App, ScheduleEvent, ScheduleHandler};
use serde_json::json;

#[derive(Default)]
struct Jobs {
    ran: Mutex<Vec<String>>,
    fail: bool,
}

#[async_trait]
impl ScheduleHandler for Jobs {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError> {
        self.ran.lock().unwrap().push(event.name);
        if self.fail {
            return Err("job failed".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Events(Mutex<usize>);

#[async_trait]
impl EventHandler for Events {
    async fn handle(&self, _: Envelope) -> Result<(), HandlerError> {
        *self.0.lock().unwrap() += 1;
        Ok(())
    }
}

fn router() -> Router {
    Router::new().route("/ping", get(|| async { "pong" }))
}

#[tokio::test]
async fn scheduler_input_runs_the_named_job() {
    let jobs = Arc::new(Jobs::default());
    let app = App::new("t", router()).on_schedule(jobs.clone());

    invoke_lambda(&app, schedule_event("end-expired-trials"))
        .await
        .unwrap();

    assert_eq!(*jobs.ran.lock().unwrap(), vec!["end-expired-trials"]);
}

#[tokio::test]
async fn eventbridge_scheduled_rule_runs_the_job_named_by_the_rule() {
    let jobs = Arc::new(Jobs::default());
    let app = App::new("t", router()).on_schedule(jobs.clone());
    let event = json!({
        "version": "0",
        "id": "53dc4d37-cffa-4f76-80c9-8b7d4a4d2eaa",
        "detail-type": "Scheduled Event",
        "source": "aws.events",
        "account": "000000000000",
        "time": "2026-01-01T00:00:00Z",
        "region": "us-east-1",
        "resources": ["arn:aws:events:us-east-1:000000000000:rule/end-expired-trials"],
        "detail": {}
    });

    invoke_lambda(&app, event).await.unwrap();

    assert_eq!(*jobs.ran.lock().unwrap(), vec!["end-expired-trials"]);
}

#[tokio::test]
async fn job_error_fails_the_invocation_so_it_is_retried() {
    let jobs = Arc::new(Jobs {
        fail: true,
        ..Default::default()
    });
    let app = App::new("t", router()).on_schedule(jobs);

    assert!(invoke_lambda(&app, schedule_event("x")).await.is_err());
}

#[tokio::test]
async fn schedule_event_without_a_handler_fails() {
    let app = App::new("t", router()).on_events(Arc::new(Events::default()));

    assert!(invoke_lambda(&app, schedule_event("x")).await.is_err());
}

#[tokio::test]
async fn sns_still_goes_to_the_event_handler_when_both_are_set() {
    let jobs = Arc::new(Jobs::default());
    let events = Arc::new(Events::default());
    let app = App::new("t", router())
        .on_events(events.clone())
        .on_schedule(jobs.clone());
    let envelope = Envelope::new("workspace.created", 1, 1, &json!({})).unwrap();

    invoke_lambda(&app, sns_event(&[envelope])).await.unwrap();

    assert_eq!(*events.0.lock().unwrap(), 1);
    assert!(jobs.ran.lock().unwrap().is_empty());
}
