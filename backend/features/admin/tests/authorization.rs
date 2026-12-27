//! Seam 1: every admin route needs the platform `admin` role.
//! Anonymous / bad token -> 401, signed-in non-admin -> 403.

mod common;

use common::{ADMIN, ADMIN_NOT_VERIFIED, ADMIN_WITHOUT_2FA, CUSTOMER, app};

const ROUTES: &[&str] = &[
    "/admin/me",
    "/admin/workspaces",
    "/admin/workspaces?q=ann",
    "/admin/workspaces/ws_missing",
    "/admin/users",
    "/admin/users?q=ann",
    "/admin/users/00000000-0000-4000-8000-000000000000",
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
    app.sign_up("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example")
        .await;
    for route in ROUTES {
        let res = app.get(route, Some(CUSTOMER)).await;
        assert_eq!(res.status, 403, "{route}");
        assert_eq!(res.body["code"], "forbidden", "{route}");
        assert!(res.body.get("items").is_none(), "{route} leaked data");
    }
}

#[tokio::test]
async fn admins_need_a_two_step_verified_session() {
    let app = app();
    for route in ROUTES {
        let res = app.get(route, Some(ADMIN_WITHOUT_2FA)).await;
        assert_eq!(res.status, 403, "{route}");
        assert_eq!(res.body["code"], "mfa_enrollment_required", "{route}");
        let res = app.get(route, Some(ADMIN_NOT_VERIFIED)).await;
        assert_eq!(res.status, 403, "{route}");
        assert_eq!(res.body["code"], "mfa_required", "{route}");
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
    assert_eq!(res.body["id"], "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01");
    assert_eq!(res.body["email"], "op@watchdog.example");
}
