//! Seam 1: admins list and toggle feature flags (global and per
//! Workspace); any domain reads them through `infra_flags::Flags`; every
//! change is in the audit log (`GET /admin/audit`).

mod common;

use std::time::Duration;

use common::{ADMIN, CUSTOMER, T0, app};
use serde_json::json;

fn reader(app: &common::TestApp) -> infra_flags::Flags {
    infra_flags::Flags::new(app.db.clone()).with_ttl(Duration::ZERO)
}

#[tokio::test]
async fn toggling_a_flag_globally_and_per_workspace() {
    let app = app();

    let res = app
        .put(
            "/admin/flags/new_dashboard",
            Some(ADMIN),
            json!({"enabled": true, "reason": "Launch"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let res = app
        .put(
            "/admin/flags/new_dashboard",
            Some(ADMIN),
            json!({"workspace_id": "ws_b", "enabled": false}),
        )
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.body,
        json!({
            "name": "new_dashboard",
            "global": {"enabled": true, "updated_at": T0, "updated_by": "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01"},
            "workspaces": [
                {"workspace_id": "ws_b", "enabled": false, "updated_at": T0, "updated_by": "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01"}
            ]
        })
    );

    // Any domain sees it.
    let flags = reader(&app);
    assert!(flags.enabled("new_dashboard", Some("ws_a")).await);
    assert!(!flags.enabled("new_dashboard", Some("ws_b")).await);

    let list = app.get("/admin/flags", Some(ADMIN)).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(list.body["items"][0], res.body);
}

#[tokio::test]
async fn clearing_a_value_removes_it() {
    let app = app();
    app.put("/admin/flags/beta", Some(ADMIN), json!({"enabled": true}))
        .await;
    let res = app
        .put("/admin/flags/beta", Some(ADMIN), json!({"enabled": null}))
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.body,
        json!({"name": "beta", "global": null, "workspaces": []})
    );
    assert!(!reader(&app).enabled("beta", None).await);
    assert_eq!(
        app.get("/admin/flags", Some(ADMIN)).await.body["items"],
        json!([])
    );
}

#[tokio::test]
async fn every_flag_change_is_audited() {
    let app = app();
    app.put(
        "/admin/flags/beta",
        Some(ADMIN),
        json!({"enabled": true, "reason": "Pilot"}),
    )
    .await;
    app.clock.advance(5);
    app.put(
        "/admin/flags/beta",
        Some(ADMIN),
        json!({"workspace_id": "ws_a", "enabled": false}),
    )
    .await;

    let res = app.get("/admin/audit", Some(ADMIN)).await;

    assert_eq!(res.status, 200);
    let items = res.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let newest = &items[0];
    assert_eq!(newest["action"], "flag.set");
    assert_eq!(newest["target"], "flag.beta");
    assert_eq!(newest["workspace_id"], "ws_a");
    assert_eq!(newest["at"], T0 + 5);
    assert_eq!(
        newest["actor"],
        json!({"id": "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01", "email": "op@watchdog.example"})
    );
    assert_eq!(newest["before"], json!(null));
    assert_eq!(newest["after"], json!(false));
    assert_eq!(items[1]["workspace_id"], json!(null));
    assert_eq!(items[1]["after"], json!(true));
    assert_eq!(items[1]["reason"], "Pilot");

    // Per Workspace.
    let ws = app.get("/admin/audit?workspace_id=ws_a", Some(ADMIN)).await;
    assert_eq!(ws.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(ws.body["next_cursor"], json!(null));
}

#[tokio::test]
async fn audit_pages_with_a_cursor() {
    let app = app();
    for i in 0..3 {
        app.clock.advance(1);
        app.put(
            &format!("/admin/flags/f{i}"),
            Some(ADMIN),
            json!({"enabled": true}),
        )
        .await;
    }
    let first = app.get("/admin/audit?limit=2", Some(ADMIN)).await;
    assert_eq!(first.body["items"].as_array().unwrap().len(), 2);
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let second = app
        .get(
            &format!("/admin/audit?limit=2&cursor={cursor}"),
            Some(ADMIN),
        )
        .await;
    assert_eq!(second.body["items"][0]["target"], "flag.f0");
    assert_eq!(second.body["next_cursor"], json!(null));

    assert_eq!(
        app.get("/admin/audit?cursor=%25%25", Some(ADMIN))
            .await
            .status,
        400
    );
    assert_eq!(
        app.get("/admin/audit?limit=0", Some(ADMIN)).await.status,
        400
    );
}

#[tokio::test]
async fn bad_flag_writes_are_refused() {
    let app = app();
    for (path, body) in [
        ("/admin/flags/Bad%20Name", json!({"enabled": true})),
        ("/admin/flags/ok", json!({"enabled": "yes"})),
        (
            "/admin/flags/ok",
            json!({"enabled": true, "workspace_id": ""}),
        ),
        ("/admin/flags/ok", json!({"enabled": true, "extra": 1})),
    ] {
        let res = app.put(path, Some(ADMIN), body.clone()).await;
        assert_eq!(res.status, 400, "{path} {body}");
        assert_eq!(res.body["code"], "invalid_flag", "{path} {body}");
    }
    assert_eq!(
        app.get("/admin/audit", Some(ADMIN)).await.body["items"],
        json!([])
    );
}

#[tokio::test]
async fn only_admins_see_or_change_flags_and_audit() {
    let app = app();
    for path in ["/admin/flags", "/admin/audit", "/admin/health"] {
        assert_eq!(app.get(path, None).await.status, 401, "{path}");
        assert_eq!(app.get(path, Some(CUSTOMER)).await.status, 403, "{path}");
    }
    let body = json!({"enabled": true});
    assert_eq!(
        app.put("/admin/flags/x", None, body.clone()).await.status,
        401
    );
    let res = app.put("/admin/flags/x", Some(CUSTOMER), body).await;
    assert_eq!(res.status, 403);
    assert!(!reader(&app).enabled("x", None).await);
}
