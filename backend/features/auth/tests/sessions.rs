//! Seam 1: refresh with rotation and reuse detection, logout, logout-all.

mod common;

use common::app;
use serde_json::json;

#[tokio::test]
async fn refresh_rotates_the_cookie_and_issues_a_new_access_token() {
    let app = app();
    let (signed_in, cookie) = app.sign_in("ann@acme.example").await;
    app.clock.advance(14 * 60);
    let res = app.with_cookie("/auth/refresh", &cookie).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    assert_eq!(res.body["new_user"], false);
    assert_eq!(res.body["user"]["id"], signed_in.body["user"]["id"]);
    let rotated = res.refresh_cookie().unwrap();
    assert_ne!(rotated, cookie);
    let token = res.body["access_token"].as_str().unwrap();
    assert_ne!(token, signed_in.body["access_token"].as_str().unwrap());
    // The old access token has expired by now, the new one works.
    app.clock.advance(2 * 60);
    let old = signed_in.body["access_token"].as_str().unwrap();
    assert!(app.verify_access_token(old).await.is_err());
    assert!(app.verify_access_token(token).await.is_ok());

    // The rotated cookie keeps working.
    let again = app.with_cookie("/auth/refresh", &rotated).await;
    assert_eq!(again.status, 200);
}

#[tokio::test]
async fn reusing_an_old_refresh_token_revokes_the_session() {
    let app = app();
    let (_, stolen) = app.sign_in("ann@acme.example").await;
    let rotated = app
        .with_cookie("/auth/refresh", &stolen)
        .await
        .refresh_cookie()
        .unwrap();

    // Someone replays the old token: rejected, and the cookie is cleared.
    let res = app.with_cookie("/auth/refresh", &stolen).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "session_expired"}));
    assert_eq!(res.refresh_cookie().as_deref(), Some(""));
    assert!(res.set_cookie.unwrap().contains("Max-Age=0"));

    // The whole family is gone: also the legitimate, newer token.
    let res = app.with_cookie("/auth/refresh", &rotated).await;
    assert_eq!(res.status, 401);
}

#[tokio::test]
async fn missing_or_unknown_cookie_is_session_expired() {
    let app = app();
    let res = app
        .post_with("/auth/refresh", None, common::Opts::default())
        .await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "session_expired"}));
    let res = app.with_cookie("/auth/refresh", "made-up-token").await;
    assert_eq!(res.status, 401);
}

#[tokio::test]
async fn unused_refresh_token_expires_after_30_days() {
    let app = app();
    let (_, cookie) = app.sign_in("ann@acme.example").await;
    app.clock.advance(30 * 86_400);
    let res = app.with_cookie("/auth/refresh", &cookie).await;
    assert_eq!(res.status, 401);
}

#[tokio::test]
async fn session_ends_after_90_days_even_when_used() {
    let app = app();
    let (_, mut cookie) = app.sign_in("ann@acme.example").await;
    for _ in 0..4 {
        app.clock.advance(20 * 86_400);
        let res = app.with_cookie("/auth/refresh", &cookie).await;
        assert_eq!(res.status, 200);
        cookie = res.refresh_cookie().unwrap();
    }
    app.clock.advance(10 * 86_400 + 1);
    assert_eq!(app.with_cookie("/auth/refresh", &cookie).await.status, 401);
}

#[tokio::test]
async fn logout_ends_only_this_session() {
    let app = app();
    let (_, laptop) = app.sign_in("ann@acme.example").await;
    let (_, phone) = app.sign_in("ann@acme.example").await;
    let res = app.with_cookie("/auth/logout", &laptop).await;
    assert_eq!(res.status, 204);
    assert!(res.set_cookie.unwrap().contains("Max-Age=0"));
    assert_eq!(app.with_cookie("/auth/refresh", &laptop).await.status, 401);
    assert_eq!(app.with_cookie("/auth/refresh", &phone).await.status, 200);
}

#[tokio::test]
async fn logout_without_a_session_is_fine() {
    let app = app();
    let res = app
        .post_with("/auth/logout", None, common::Opts::default())
        .await;
    assert_eq!(res.status, 204);
}

#[tokio::test]
async fn logout_all_ends_every_session_of_the_user_only() {
    let app = app();
    let (_, laptop) = app.sign_in("ann@acme.example").await;
    let (_, phone) = app.sign_in("ann@acme.example").await;
    let (_, ben) = app.sign_in("ben@acme.example").await;
    let res = app.with_cookie("/auth/logout-all", &phone).await;
    assert_eq!(res.status, 204);
    assert_eq!(app.with_cookie("/auth/refresh", &laptop).await.status, 401);
    assert_eq!(app.with_cookie("/auth/refresh", &phone).await.status, 401);
    assert_eq!(app.with_cookie("/auth/refresh", &ben).await.status, 200);

    // Signing in again starts a fresh session.
    app.clock.advance(3600);
    let (_, fresh) = app.sign_in("ann@acme.example").await;
    assert_eq!(app.with_cookie("/auth/refresh", &fresh).await.status, 200);
}

#[tokio::test]
async fn logout_all_needs_a_valid_session() {
    let app = app();
    let res = app.with_cookie("/auth/logout-all", "made-up-token").await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "session_expired"}));
}

#[tokio::test]
async fn admin_role_on_the_user_reaches_the_token_at_refresh() {
    use auth::data::datasources::db_datasource::UserRow;
    use infra_db::Key;

    let app = app();
    let (res, cookie) = app.sign_in("op@watchdog.example").await;
    let id = res.body["user"]["id"].as_str().unwrap().to_owned();
    let users = app.db.table::<UserRow>();
    let mut row = users.get(&Key::single(&id)).await.unwrap().unwrap();
    row.roles = vec!["admin".to_owned()];
    users.put(&row).await.unwrap();

    let res = app.with_cookie("/auth/refresh", &cookie).await;
    assert_eq!(res.body["user"]["roles"], json!(["admin"]));
    let user = app
        .verify_access_token(res.body["access_token"].as_str().unwrap())
        .await
        .unwrap();
    assert!(user.is_admin());
}
