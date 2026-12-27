//! Seam 1: email code sign-up / sign-in (request-code -> email -> verify-code).

mod common;

use auth::data::datasources::db_datasource::{LoginIdentityRow, UserRow, identity_key, user_key};
use auth::data::repository_impl::DbCodes;
use common::{T0, app};
use serde_json::json;

#[tokio::test]
async fn first_sign_in_creates_the_user_and_returns_a_session() {
    let app = app();
    let res = app.request_code(" Ann@Acme.example ").await;
    assert_eq!(res.status, 202);
    assert_eq!(res.body, json!({"status": "code_sent"}));

    let mails = app.mails_to("ann@acme.example");
    assert_eq!(mails.len(), 1);
    let code = app.last_code("ann@acme.example");
    assert!(mails[0].0.contains(&code), "subject carries the code");
    assert!(mails[0].1.contains("10 minutes"));

    let res = app.verify("ann@acme.example", &code).await;
    assert_eq!(res.status, 200, "{:?}", res.body);
    assert_eq!(res.body["token_type"], "Bearer");
    assert_eq!(res.body["expires_in"], 900);
    assert_eq!(res.body["new_user"], true);
    assert_eq!(res.body["user"]["email"], "ann@acme.example");
    assert_eq!(res.body["user"]["roles"], json!([]));
    let user_id = res.body["user"]["id"].as_str().unwrap().to_owned();
    assert!(!user_id.starts_with("user_"));

    // The access token works for every other feature.
    let user = app
        .verify_access_token(res.body["access_token"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(user.id.as_str(), user_id);
    assert_eq!(user.email, "ann@acme.example");
    assert!(user.email_verified);

    // Refresh cookie: HttpOnly, Secure, SameSite, scoped to /auth.
    let cookie = res.set_cookie.clone().unwrap();
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Path=/auth",
        "Max-Age=",
    ] {
        assert!(cookie.contains(attr), "{cookie} lacks {attr}");
    }
    assert!(res.refresh_cookie().unwrap().len() >= 40);
    assert!(
        !res.body
            .to_string()
            .contains(&res.refresh_cookie().unwrap())
    );

    // Stored: user + Login Identity (method email, normalized subject).
    let identity = app
        .db
        .table::<LoginIdentityRow>()
        .get(&identity_key("email", "ann@acme.example"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(identity.user_id, user_id);
    let row = app
        .db
        .table::<UserRow>()
        .get(&user_key(&user_id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.email, "ann@acme.example");
    assert_eq!(row.created_at, T0);
}

#[tokio::test]
async fn second_sign_in_returns_the_same_user() {
    let app = app();
    let (first, _) = app.sign_in("ann@acme.example").await;
    let (second, _) = app.sign_in("ANN@acme.example").await;
    assert_eq!(second.body["new_user"], false);
    assert_eq!(second.body["user"]["id"], first.body["user"]["id"]);
}

#[tokio::test]
async fn email_is_localized() {
    let app = app();
    let res = app
        .post(
            "/auth/request-code",
            json!({"email": "vi@acme.example", "locale": "vi"}),
        )
        .await;
    assert_eq!(res.status, 202);
    let (subject, body) = app.mails_to("vi@acme.example").pop().unwrap();
    assert!(subject.contains("mã đăng nhập"), "{subject}");
    assert!(body.contains("10 phút"), "{body}");
}

#[tokio::test]
async fn new_and_existing_users_get_the_same_answer() {
    let app = app();
    app.sign_in("ann@acme.example").await;
    app.clock.advance(3600);
    let known = app.request_code("ann@acme.example").await;
    let unknown = app.request_code("nobody@acme.example").await;
    assert_eq!(known.status, unknown.status);
    assert_eq!(known.body, unknown.body);
    // Both get a Login Attempt cookie (random value, same shape).
    let shape = |r: &common::Res| {
        let c = r.cookie_header("saas_template_login").unwrap().to_owned();
        let value = r.cookie("saas_template_login").unwrap();
        c.replace(&value, "x")
    };
    assert_eq!(shape(&known), shape(&unknown));
}

#[tokio::test]
async fn disposable_and_malformed_emails_get_no_code() {
    let app = app();
    let res = app.request_code("x@mailinator.com").await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body, json!({"code": "disposable_email"}));
    for bad in ["", "no-at", "a@b"] {
        let res = app.request_code(bad).await;
        assert_eq!(res.status, 422, "{bad}");
        assert_eq!(res.body, json!({"code": "invalid_email"}));
    }
    assert!(app.mail.sent().is_empty());
    let res = app.post("/auth/request-code", json!({"mail": 1})).await;
    assert_eq!(res.status, 400);
    assert_eq!(res.body, json!({"code": "invalid_body"}));
}

#[tokio::test]
async fn wrong_code_is_rejected_then_the_right_one_works() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let res = app.verify("ann@acme.example", wrong).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "invalid_code"}));
    assert!(res.set_cookie.is_none());
    let res = app.verify("ann@acme.example", &code).await;
    assert_eq!(res.status, 200);
}

#[tokio::test]
async fn code_works_only_once() {
    let app = app();
    let (_, _) = app.sign_in("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    let res = app.verify("ann@acme.example", &code).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "code_expired"}));
}

#[tokio::test]
async fn code_expires_after_ten_minutes() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    app.clock.advance(10 * 60 + 1);
    let res = app.verify("ann@acme.example", &code).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "code_expired"}));
}

#[tokio::test]
async fn code_still_works_just_before_expiry() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    app.clock.advance(10 * 60 - 1);
    assert_eq!(app.verify("ann@acme.example", &code).await.status, 200);
}

#[tokio::test]
async fn new_code_replaces_the_old_one() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let old = app.last_code("ann@acme.example");
    app.request_code("ann@acme.example").await;
    let new = app.last_code("ann@acme.example");
    if old != new {
        assert_eq!(app.verify("ann@acme.example", &old).await.status, 401);
    }
    assert_eq!(app.verify("ann@acme.example", &new).await.status, 200);
}

#[tokio::test]
async fn no_pending_code_is_code_expired() {
    let app = app();
    let res = app.verify("ann@acme.example", "123456").await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, json!({"code": "code_expired"}));
}

#[tokio::test]
async fn five_wrong_attempts_lock_the_code() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    let wrong: Vec<String> = (0..6)
        .map(|i| format!("{i}{i}{i}{i}{i}{i}"))
        .filter(|w| *w != code)
        .take(5)
        .collect();
    for (i, w) in wrong.iter().enumerate() {
        let res = app.verify("ann@acme.example", w).await;
        let expected = if i < 4 {
            "invalid_code"
        } else {
            "too_many_attempts"
        };
        assert_eq!(res.body["code"], expected, "attempt {}", i + 1);
    }
    // Even the right code no longer works: a new code is needed.
    let res = app.verify("ann@acme.example", &code).await;
    assert_eq!(res.status, 429);
    assert_eq!(res.body, json!({"code": "too_many_attempts"}));
    app.clock.advance(60);
    app.request_code("ann@acme.example").await;
    let fresh = app.last_code("ann@acme.example");
    assert_eq!(app.verify("ann@acme.example", &fresh).await.status, 200);
}

#[tokio::test]
async fn code_is_stored_hashed() {
    let app = app();
    app.request_code("ann@acme.example").await;
    let code = app.last_code("ann@acme.example");
    let attempt = app.browser.get("saas_template_login").unwrap();
    let rows = DbCodes::new(app.db.clone())
        .rows_of("ann@acme.example")
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let stored = serde_json::to_string(&rows[0]).unwrap();
    assert!(!stored.contains(&code));
    assert!(
        !stored.contains(&attempt),
        "the attempt token is stored hashed"
    );
}
