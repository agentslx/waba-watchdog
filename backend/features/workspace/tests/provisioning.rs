//! Seam 1: first authenticated call provisions a Workspace with the caller
//! as owner Member, exactly once.

mod common;

use common::{ANN, BEN, DISPOSABLE, UNVERIFIED, app};
use infra_db::Query;
use serde_json::json;
use workspace::data::datasources::db_datasource::{MEMBERS_BY_USER, MemberRow};

async fn memberships(app: &common::TestApp, user_id: &str) -> Vec<MemberRow> {
    app.db
        .table::<MemberRow>()
        .query(Query::index(MEMBERS_BY_USER, user_id))
        .await
        .unwrap()
        .items
}

#[tokio::test]
async fn first_call_creates_workspace_with_owner_member_and_defaults() {
    let app = app();
    let res = app.get("/workspace", Some(ANN)).await;

    assert_eq!(res.status, 200);
    let b = &res.body;
    assert_eq!(b["user"]["id"], "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01");
    assert_eq!(b["user"]["email"], "ann@acme.example");
    assert_eq!(b["user"]["language"], json!(null));
    assert_eq!(b["member"]["role"], "owner");
    assert_eq!(b["workspace"]["timezone"], "UTC");
    assert_eq!(b["workspace"]["currency"], "USD");
    assert_eq!(b["workspace"]["onboarding_completed"], false);
    assert!(b["workspace"]["id"].as_str().unwrap().starts_with("ws_"));

    let rows = memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].workspace_id, b["workspace"]["id"].as_str().unwrap());
    assert_eq!(rows[0].role, "owner");
}

#[tokio::test]
async fn second_call_returns_the_same_workspace() {
    let app = app();
    let first = app.get("/workspace", Some(ANN)).await;
    let second = app.get("/workspace", Some(ANN)).await;

    assert_eq!(second.status, 200);
    assert_eq!(
        first.body["workspace"]["id"],
        second.body["workspace"]["id"]
    );
    assert_eq!(
        memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn concurrent_first_calls_still_create_one_workspace() {
    let app = app();
    let (a, b, c) = tokio::join!(
        app.get("/workspace", Some(ANN)),
        app.get("/workspace", Some(ANN)),
        app.get("/workspace", Some(ANN)),
    );

    for r in [&a, &b, &c] {
        assert_eq!(r.status, 200);
        assert_eq!(r.body["workspace"]["id"], a.body["workspace"]["id"]);
    }
    assert_eq!(
        memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn each_user_gets_their_own_workspace() {
    let app = app();
    let ann = app.get("/workspace", Some(ANN)).await;
    let ben = app.get("/workspace", Some(BEN)).await;

    assert_eq!(ben.body["user"]["email"], "ben@agency.example");
    assert_ne!(ann.body["workspace"]["id"], ben.body["workspace"]["id"]);
}

#[tokio::test]
async fn any_authenticated_route_provisions_first() {
    let app = app();
    let res = app
        .patch("/workspace/me", Some(ANN), json!({"language": "vi"}))
        .await;

    assert_eq!(res.status, 200);
    assert_eq!(res.body["member"]["role"], "owner");
    assert_eq!(
        memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn requests_without_a_valid_token_are_401_and_provision_nothing() {
    let app = app();
    for token in [None, Some("forged")] {
        assert_eq!(app.get("/workspace", token).await.status, 401);
        assert_eq!(
            app.patch("/workspace", token, json!({"timezone": "UTC"}))
                .await
                .status,
            401
        );
        let res = app
            .patch("/workspace/me", token, json!({"language": "vi"}))
            .await;
        assert_eq!(res.status, 401);
        assert_eq!(res.body, json!({"code": "unauthorized"}));
    }
}

#[tokio::test]
async fn disposable_email_is_403_with_stable_code_and_no_workspace() {
    let app = app();
    let res = app.get("/workspace", Some(DISPOSABLE)).await;

    assert_eq!(res.status, 403);
    assert_eq!(res.body, json!({"code": "disposable_email"}));
    assert!(
        memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0d01")
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn unverified_email_is_403_and_no_workspace() {
    let app = app();
    let res = app.get("/workspace", Some(UNVERIFIED)).await;

    assert_eq!(res.status, 403);
    assert_eq!(res.body, json!({"code": "email_not_verified"}));
    assert!(
        memberships(&app, "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0e01")
            .await
            .is_empty()
    );
}
