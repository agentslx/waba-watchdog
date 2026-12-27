//! Seam 1: `GET /workspace/features` tells the app which client-visible
//! catalog flags are on for the caller's Workspace.

mod common;

use common::{ANN, BEN, app};
use infra_flags::{FlagStore, Scope};
use serde_json::json;

#[tokio::test]
async fn defaults_when_nothing_is_set() {
    let app = app();
    let res = app.get("/workspace/features", Some(ANN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    // `ops_only` is not client-visible.
    assert_eq!(
        res.body,
        json!({"features": {"basic_page": true, "ai_summary": false, "banner": false}})
    );
}

#[tokio::test]
async fn overrides_apply_per_workspace() {
    let app = app();
    let ann_ws = app.get("/workspace", Some(ANN)).await.body["workspace"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let store = FlagStore::new(app.db.clone());
    store
        .set(
            "ai_summary",
            &Scope::Workspace(ann_ws.clone()),
            Some(true),
            1,
            "op",
        )
        .await
        .unwrap();
    store
        .set("basic_page", &Scope::Global, Some(false), 1, "op")
        .await
        .unwrap();
    store
        .set("banner", &Scope::Global, Some(true), 1, "op")
        .await
        .unwrap();

    let ann = app.get("/workspace/features", Some(ANN)).await;
    let ben = app.get("/workspace/features", Some(BEN)).await;

    assert_eq!(
        ann.body["features"],
        json!({"basic_page": false, "ai_summary": true, "banner": true})
    );
    assert_eq!(
        ben.body["features"],
        json!({"basic_page": false, "ai_summary": false, "banner": true})
    );
}

#[tokio::test]
async fn needs_a_signed_in_user() {
    let app = app();
    assert_eq!(app.get("/workspace/features", None).await.status, 401);
}
