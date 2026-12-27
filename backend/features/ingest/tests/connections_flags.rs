//! Seam 1: the `waba_connections` feature flag gates every `/connections`
//! route (403 `feature_disabled`) after auth and before any Meta call or
//! write. Uses the real product catalog: on by default.

mod common;

use common::connections::{ANN, BEN, ConnectionsApp, META_TOKEN, META_TOKEN_2};
use serde_json::json;
use shared_entities::flag_catalog::WABA_CONNECTIONS;

#[tokio::test]
async fn waba_connections_is_on_by_default() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    assert_eq!(app.list(ANN).await.status, 200);
    assert_eq!(app.connect(ANN, META_TOKEN).await.status, 201);
}

#[tokio::test]
async fn off_for_a_workspace_refuses_every_route_without_calling_meta() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    let created = app.connect(ANN, META_TOKEN).await;
    let id = created.body["connection"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.set_flag(WABA_CONNECTIONS, Some(&ws), Some(false)).await;
    let meta_calls = app.meta.requests().len();

    let list = app.list(ANN).await;
    assert_eq!(list.status, 403);
    assert_eq!(list.body, json!({"code": "feature_disabled"}));
    let connect = app.connect(ANN, META_TOKEN_2).await;
    assert_eq!(connect.status, 403);
    assert_eq!(connect.body["code"], "feature_disabled");
    let rotate = app
        .call(
            "PUT",
            &format!("/connections/{id}/token"),
            Some(ANN),
            Some(json!({ "system_user_token": META_TOKEN_2 })),
        )
        .await;
    assert_eq!(rotate.status, 403);
    assert_eq!(rotate.body["code"], "feature_disabled");
    let remove = app
        .call("DELETE", &format!("/connections/{id}"), Some(ANN), None)
        .await;
    assert_eq!(remove.status, 403);
    assert_eq!(remove.body["code"], "feature_disabled");
    assert_eq!(app.meta.requests().len(), meta_calls, "Meta not called");

    // Another Workspace is not affected.
    app.workspace_of(BEN).await;
    assert_eq!(app.list(BEN).await.status, 200);

    // Back on (override cleared): the connection is still there, unchanged.
    app.set_flag(WABA_CONNECTIONS, Some(&ws), None).await;
    let list = app.list(ANN).await;
    assert_eq!(list.status, 200);
    let connections = list.body["connections"].as_array().unwrap();
    assert_eq!(connections.len(), 1);
    assert_eq!(connections[0]["token_last4"], "abcd");
}

#[tokio::test]
async fn off_globally_still_needs_auth_first() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.set_flag(WABA_CONNECTIONS, None, Some(false)).await;
    assert_eq!(
        app.call("GET", "/connections", None, None).await.status,
        401
    );
    assert_eq!(app.list(ANN).await.status, 403);
}
