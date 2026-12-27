//! Seam 1: a new Workspace is announced once on the event bus
//! (`workspace.created`), so `billing` can start the Pro trial.

mod common;

use common::{ANN, UNVERIFIED, app};
use shared_entities::workspace::{VERSION, WorkspaceCreated, event_types};

#[tokio::test]
async fn first_call_publishes_workspace_created_once() {
    let app = app();
    let first = app.get("/workspace", Some(ANN)).await;
    app.get("/workspace", Some(ANN)).await;

    let events = app.bus.published_of(event_types::WORKSPACE_CREATED);
    assert_eq!(events.len(), 1);
    let ws = first.body["workspace"]["id"].as_str().unwrap();
    let e = &events[0];
    assert_eq!(e.version, VERSION);
    assert_eq!(e.workspace_id.as_deref(), Some(ws));
    assert_eq!(e.id, format!("workspace.created:{ws}"));
    let payload: WorkspaceCreated = e.decode().unwrap();
    assert_eq!(payload.workspace_id, ws);
    assert_eq!(
        payload.owner_user_id,
        "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01"
    );
    assert_eq!(
        payload.created_at,
        first.body["workspace"]["created_at"].as_i64().unwrap()
    );
    assert_eq!(
        payload.created_at,
        common::T0,
        "provisioning time comes from the clock"
    );
    assert_eq!(e.occurred_at, payload.created_at);
}

#[tokio::test]
async fn concurrent_first_calls_publish_one_event() {
    let app = app();
    tokio::join!(
        app.get("/workspace", Some(ANN)),
        app.get("/workspace", Some(ANN)),
        app.get("/workspace", Some(ANN)),
    );
    assert_eq!(
        app.bus.published_of(event_types::WORKSPACE_CREATED).len(),
        1
    );
}

#[tokio::test]
async fn no_workspace_no_event() {
    let app = app();
    app.get("/workspace", Some(UNVERIFIED)).await;
    assert!(app.bus.published().is_empty());
}
