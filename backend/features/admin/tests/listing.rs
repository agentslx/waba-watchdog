//! Seam 1: an admin lists and searches Workspaces and users written by the
//! `workspace` feature (sign-up through its API), with paging and details.

mod common;

use common::{ADMIN, TestApp, app};
use infra_db::Db;
use serde_json::Value;
use workspace::data::datasources::db_datasource::{MemberRow, UserProfileRow, WorkspaceRow};

/// Stores one signed-up user with a chosen `created_at`, the same rows
/// `GET /workspace` writes (so ordering can be checked).
async fn seed(db: &Db, n: i64, email: &str, onboarded: bool) -> (String, String) {
    let user_id = format!("00000000-0000-4000-8000-{n:012}");
    let workspace_id = format!("ws_{n:03}");
    let created_at = 1_798_000_000 + n;
    db.table::<UserProfileRow>()
        .put(&UserProfileRow {
            user_id: user_id.clone(),
            email: email.to_owned(),
            language: None,
            workspace_id: workspace_id.clone(),
            created_at,
        })
        .await
        .unwrap();
    db.table::<WorkspaceRow>()
        .put(&WorkspaceRow {
            workspace_id: workspace_id.clone(),
            timezone: "UTC".to_owned(),
            currency: "USD".to_owned(),
            currency_source: "default".to_owned(),
            onboarding_completed: onboarded,
            created_by: user_id.clone(),
            created_at,
        })
        .await
        .unwrap();
    db.table::<MemberRow>()
        .put(&MemberRow {
            workspace_id: workspace_id.clone(),
            user_id: user_id.clone(),
            role: "owner".to_owned(),
            joined_at: created_at,
        })
        .await
        .unwrap();
    (user_id, workspace_id)
}

fn ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn all_pages(app: &TestApp, path: &str, limit: usize) -> Vec<String> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let mut out = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let url = match &cursor {
            Some(c) => format!("{path}{sep}limit={limit}&cursor={c}"),
            None => format!("{path}{sep}limit={limit}"),
        };
        let res = app.get(&url, Some(ADMIN)).await;
        assert_eq!(res.status, 200, "{url}: {}", res.body);
        assert!(res.body["items"].as_array().unwrap().len() <= limit);
        out.extend(ids(&res.body));
        match res.body["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => return out,
        }
    }
    panic!("paging did not end");
}

#[tokio::test]
async fn signed_up_workspaces_are_listed_with_owner_and_onboarding_state() {
    let app = app();
    let ann_ws = app
        .sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example")
        .await;
    let ben_ws = app
        .sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "Ben@Agency.example")
        .await;
    app.complete_onboarding("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "ben@agency.example")
        .await;

    let res = app.get("/admin/workspaces", Some(ADMIN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    let items = res.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let ann = items.iter().find(|i| i["id"] == ann_ws.as_str()).unwrap();
    assert_eq!(ann["owner"]["id"], "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01");
    assert_eq!(ann["owner"]["email"], "ann@acme.example");
    assert_eq!(ann["onboarding"], "pending");
    assert_eq!(ann["timezone"], "UTC");
    assert_eq!(ann["currency"], "USD");
    assert!(ann["created_at"].as_i64().unwrap() > 1_700_000_000);
    let ben = items.iter().find(|i| i["id"] == ben_ws.as_str()).unwrap();
    assert_eq!(ben["owner"]["email"], "ben@agency.example");
    assert_eq!(ben["onboarding"], "completed");
    assert_eq!(res.body["next_cursor"], Value::Null);
}

#[tokio::test]
async fn workspaces_are_newest_first_and_page_without_gaps_or_repeats() {
    let app = app();
    for n in 1..=7 {
        seed(&app.db, n, &format!("owner{n}@acme.example"), false).await;
    }
    let listed = all_pages(&app, "/admin/workspaces", 3).await;
    let expected: Vec<String> = (1..=7).rev().map(|n| format!("ws_{n:03}")).collect();
    assert_eq!(listed, expected);
}

#[tokio::test]
async fn workspaces_are_found_by_owner_email_prefix_case_insensitive() {
    let app = app();
    seed(&app.db, 1, "ann@acme.example", false).await;
    seed(&app.db, 2, "anna@other.example", true).await;
    seed(&app.db, 3, "ben@acme.example", false).await;

    let res = app.get("/admin/workspaces?q=ANN", Some(ADMIN)).await;
    assert_eq!(res.status, 200);
    assert_eq!(ids(&res.body), vec!["ws_001", "ws_002"]);
    assert_eq!(res.body["items"][1]["owner"]["email"], "anna@other.example");

    let res = app.get("/admin/workspaces?q=zed", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), Vec::<String>::new());

    assert_eq!(
        all_pages(&app, "/admin/workspaces?q=a", 1).await,
        vec!["ws_001", "ws_002"]
    );
}

#[tokio::test]
async fn a_workspace_is_found_by_its_id() {
    let app = app();
    seed(&app.db, 1, "ann@acme.example", false).await;
    seed(&app.db, 2, "ben@acme.example", false).await;

    let res = app.get("/admin/workspaces?q=ws_002", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), vec!["ws_002"]);
    let res = app.get("/admin/workspaces?q=ws_999", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), Vec::<String>::new());
}

/// The list shows each Workspace's Plan from the local copy of billing's
/// `entitlements.changed` (latest `changed_at` wins; no copy yet = Free).
#[tokio::test]
async fn workspaces_show_their_plan_from_entitlements_changed() {
    use shared_entities::entitlements::PlanId;

    let app = app();
    seed(&app.db, 1, "ann@acme.example", false).await;
    seed(&app.db, 2, "ben@acme.example", false).await;
    seed(&app.db, 3, "cat@acme.example", false).await;
    app.plan_changed("ws_001", PlanId::Pro, Some(1_799_000_000), 100)
        .await;
    app.plan_changed("ws_002", PlanId::Agency, None, 200).await;
    // An older event arriving late does not undo the newer one.
    app.plan_changed("ws_002", PlanId::Starter, None, 150).await;

    let res = app.get("/admin/workspaces", Some(ADMIN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    let plans: Vec<(String, Value, Value)> = res.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["id"].as_str().unwrap().to_owned(),
                w["plan"].clone(),
                w["trial_ends_at"].clone(),
            )
        })
        .collect();
    assert_eq!(
        plans,
        vec![
            ("ws_003".to_owned(), "free".into(), Value::Null),
            ("ws_002".to_owned(), "agency".into(), Value::Null),
            ("ws_001".to_owned(), "pro".into(), 1_799_000_000.into()),
        ]
    );
    let res = app.get("/admin/workspaces?q=ws_002", Some(ADMIN)).await;
    assert_eq!(res.body["items"][0]["plan"], "agency");
}

/// Admin assumes no Workspace id format: any exact id is found.
#[tokio::test]
async fn a_workspace_is_found_by_an_id_of_any_shape() {
    let app = app();
    let (user_id, _) = seed(&app.db, 1, "ann@acme.example", false).await;
    app.db
        .table::<WorkspaceRow>()
        .put(&WorkspaceRow {
            workspace_id: "team-42".to_owned(),
            timezone: "UTC".to_owned(),
            currency: "USD".to_owned(),
            currency_source: "default".to_owned(),
            onboarding_completed: false,
            created_by: user_id,
            created_at: 1_798_000_100,
        })
        .await
        .unwrap();

    let res = app.get("/admin/workspaces?q=team-42", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), vec!["team-42"]);
    // No match as an id: falls back to the owner email prefix.
    let res = app.get("/admin/workspaces?q=ann", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), vec!["ws_001"]);
}

#[tokio::test]
async fn workspace_detail_lists_its_members() {
    let app = app();
    let ws = app
        .sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example")
        .await;

    let res = app
        .get(&format!("/admin/workspaces/{ws}"), Some(ADMIN))
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["workspace"]["id"], ws.as_str());
    assert_eq!(res.body["workspace"]["owner"]["email"], "ann@acme.example");
    let members = res.body["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(
        members[0]["user_id"],
        "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01"
    );
    assert_eq!(members[0]["email"], "ann@acme.example");
    assert_eq!(members[0]["role"], "owner");

    let res = app.get("/admin/workspaces/ws_missing", Some(ADMIN)).await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "not_found");
}

#[tokio::test]
async fn users_are_listed_by_email_and_searched_by_prefix() {
    let app = app();
    app.sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "ben@agency.example")
        .await;
    app.sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "Ann@Acme.example")
        .await;
    app.sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03", "cat@acme.example")
        .await;

    let res = app.get("/admin/users", Some(ADMIN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        ids(&res.body),
        vec![
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01",
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02",
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03"
        ]
    );
    let ann = &res.body["items"][0];
    assert_eq!(ann["email"], "ann@acme.example");
    assert_eq!(ann["language"], Value::Null);
    assert!(ann["workspace_id"].as_str().unwrap().starts_with("ws_"));
    assert!(ann["created_at"].as_i64().is_some());

    let res = app.get("/admin/users?q=B", Some(ADMIN)).await;
    assert_eq!(ids(&res.body), vec!["8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02"]);
    let res = app
        .get(
            "/admin/users?q=8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03",
            Some(ADMIN),
        )
        .await;
    assert_eq!(ids(&res.body), vec!["8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03"]);

    assert_eq!(
        all_pages(&app, "/admin/users", 2).await,
        vec![
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01",
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02",
            "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c03"
        ]
    );
}

#[tokio::test]
async fn user_detail_shows_their_workspaces() {
    let app = app();
    let ws = app
        .sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example")
        .await;

    let res = app
        .get(
            "/admin/users/8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01",
            Some(ADMIN),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["user"]["email"], "ann@acme.example");
    let memberships = res.body["memberships"].as_array().unwrap();
    assert_eq!(memberships.len(), 1);
    assert_eq!(memberships[0]["workspace_id"], ws.as_str());
    assert_eq!(memberships[0]["role"], "owner");

    let res = app
        .get(
            "/admin/users/00000000-0000-4000-8000-000000000000",
            Some(ADMIN),
        )
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "not_found");
}

#[tokio::test]
async fn bad_paging_input_is_rejected() {
    let app = app();
    seed(&app.db, 1, "ann@acme.example", false).await;
    for path in [
        "/admin/workspaces?limit=0",
        "/admin/workspaces?limit=101",
        "/admin/workspaces?limit=x",
        "/admin/workspaces?cursor=garbage",
        "/admin/users?cursor=garbage",
    ] {
        let res = app.get(path, Some(ADMIN)).await;
        assert_eq!(res.status, 400, "{path}");
        assert_eq!(res.body["code"], "invalid_query", "{path}");
    }
}
