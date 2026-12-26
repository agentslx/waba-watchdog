//! Seam 1: every admin route needs the platform `admin` role.
//! Anonymous / bad token -> 401, signed-in non-admin -> 403.

mod common;

use common::{ADMIN, CUSTOMER, app};

const ROUTES: &[&str] = &[
    "/admin/me",
    "/admin/workspaces",
    "/admin/workspaces?q=ann",
    "/admin/workspaces/ws_missing",
    "/admin/users",
    "/admin/users?q=ann",
    "/admin/users/user_missing",
];

#[tokio::test]
async fn anonymous_calls_are_unauthorized() {
    let app = app();
    for route in ROUTES {
        let res = app.get(route, None).await;
        assert_eq!(res.status, 401, "{route}");
        assert_eq!(res.body["code"], "unauthorized", "{route}");
    }
}

#[tokio::test]
async fn invalid_tokens_are_unauthorized() {
    let app = app();
    for route in ROUTES {
        let res = app.get(route, Some("not-a-token")).await;
        assert_eq!(res.status, 401, "{route}");
    }
}

#[tokio::test]
async fn signed_in_non_admins_are_forbidden() {
    let app = app();
    app.sign_up("user_ann", "ann@acme.example").await;
    for route in ROUTES {
        let res = app.get(route, Some(CUSTOMER)).await;
        assert_eq!(res.status, 403, "{route}");
        assert_eq!(res.body["code"], "forbidden", "{route}");
        assert!(res.body.get("items").is_none(), "{route} leaked data");
    }
}

#[tokio::test]
async fn auth_is_checked_before_the_query() {
    let app = app();
    assert_eq!(
        app.get("/admin/workspaces?limit=oops", None).await.status,
        401
    );
    assert_eq!(
        app.get("/admin/workspaces?limit=oops", Some(CUSTOMER))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn admin_sees_who_they_are() {
    let app = app();
    let res = app.get("/admin/me", Some(ADMIN)).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["id"], "user_op");
    assert_eq!(res.body["email"], "op@watchdog.example");
}
