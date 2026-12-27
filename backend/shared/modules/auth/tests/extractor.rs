//! `AuthUser` / `AdminUser` extractors in a tiny router, plus the dev mode guard.
#![cfg(all(feature = "testing", feature = "dev"))]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use axum::routing::get;
use infra_auth::dev::DevTokenVerifier;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{
    AdminUser, AuthUser, SharedVerifier, TokenVerifier, User, UserId, dev_mode_allowed_in,
};
use infra_runtime::testing::send;

fn router(verifier: SharedVerifier) -> Router {
    Router::new()
        .route("/me", get(|AuthUser(u): AuthUser| async move { u.email }))
        .route(
            "/admin",
            get(|AdminUser(u): AdminUser| async move { u.email }),
        )
        .with_state(verifier)
}

fn fake() -> SharedVerifier {
    Arc::new(
        FakeTokenVerifier::new()
            .with(
                "t-ann",
                User::new(UserId::new("u1"), "ann@example.com", true, vec![]),
            )
            .with(
                "t-root",
                User::new(
                    UserId::new("u2"),
                    "root@example.com",
                    true,
                    vec!["admin".into()],
                )
                .with_amr(&["email", "otp"])
                .with_mfa_enrolled(true),
            )
            .with(
                "t-root-no-2fa",
                User::new(
                    UserId::new("u3"),
                    "root3@example.com",
                    true,
                    vec!["admin".into()],
                )
                .with_amr(&["email"]),
            )
            .with(
                "t-root-step-up",
                User::new(
                    UserId::new("u4"),
                    "root4@example.com",
                    true,
                    vec!["admin".into()],
                )
                .with_amr(&["google"])
                .with_mfa_enrolled(true),
            ),
    )
}

async fn call(verifier: SharedVerifier, path: &str, auth: Option<&str>) -> (u16, String) {
    let mut req = Request::get(path);
    if let Some(a) = auth {
        req = req.header("authorization", a);
    }
    let res = send(router(verifier), req.body(Body::empty()).unwrap()).await;
    (res.status.as_u16(), res.body)
}

#[tokio::test]
async fn valid_bearer_token_reaches_the_handler() {
    assert_eq!(
        call(fake(), "/me", Some("Bearer t-ann")).await,
        (200, "ann@example.com".into())
    );
}

#[tokio::test]
async fn missing_malformed_or_unknown_token_is_401_with_stable_code() {
    for auth in [
        None,
        Some("t-ann"),
        Some("Basic t-ann"),
        Some("Bearer "),
        Some("Bearer nope"),
    ] {
        let (status, body) = call(fake(), "/me", auth).await;
        assert_eq!(status, 401, "{auth:?}");
        assert_eq!(body, r#"{"code":"unauthorized"}"#);
    }
}

/// Behind the edge Worker, `Authorization` carries the SigV4 signature and
/// the user's bearer token arrives in `X-Client-Authorization`.
#[tokio::test]
async fn bearer_from_the_edge_header_wins_over_sigv4_authorization() {
    let req = Request::get("/me")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIA/x, SignedHeaders=host, Signature=abc",
        )
        .header("x-client-authorization", "Bearer t-ann")
        .body(Body::empty())
        .unwrap();
    let res = send(router(fake()), req).await;
    assert_eq!(
        (res.status.as_u16(), res.body.as_str()),
        (200, "ann@example.com")
    );

    let req = Request::get("/me")
        .header("authorization", "Bearer t-ann")
        .header("x-client-authorization", "Bearer nope")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(router(fake()), req).await.status.as_u16(), 401);
}

#[tokio::test]
async fn admin_route_needs_admin_role() {
    assert_eq!(call(fake(), "/admin", Some("Bearer t-root")).await.0, 200);
    assert_eq!(
        call(fake(), "/admin", Some("Bearer t-ann")).await,
        (403, r#"{"code":"forbidden"}"#.into())
    );
    assert_eq!(call(fake(), "/admin", None).await.0, 401);
}

#[tokio::test]
async fn admin_route_needs_a_second_factor() {
    // Admin without TOTP enrolled: the portal must send them to enrollment.
    assert_eq!(
        call(fake(), "/admin", Some("Bearer t-root-no-2fa")).await,
        (403, r#"{"code":"mfa_enrollment_required"}"#.into())
    );
    // Enrolled, but this session did not pass the second factor.
    assert_eq!(
        call(fake(), "/admin", Some("Bearer t-root-step-up")).await,
        (403, r#"{"code":"mfa_required"}"#.into())
    );
    // Plain user routes never need it.
    assert_eq!(
        call(fake(), "/me", Some("Bearer t-root-no-2fa")).await.0,
        200
    );
}

#[tokio::test]
async fn dev_tokens_bypass_the_second_factor() {
    // Local dev only (AUTH_MODE=dev is refused in prod and on Lambda).
    let token = DevTokenVerifier::token("dev_1", "dev@example.com", true, Some("admin"));
    let verifier: SharedVerifier = Arc::new(DevTokenVerifier);
    assert_eq!(
        call(verifier, "/admin", Some(&format!("Bearer {token}"))).await,
        (200, "dev@example.com".into())
    );
}

#[tokio::test]
async fn dev_tokens_round_trip() {
    let token = DevTokenVerifier::token("dev_1", "Dev@Example.com", true, Some("admin"));
    let user = DevTokenVerifier.verify(&token).await.unwrap();
    assert_eq!(user.id.as_str(), "dev_1");
    assert_eq!(user.email, "dev@example.com");
    assert!(user.email_verified && user.is_admin());
    assert!(DevTokenVerifier.verify("dev.%%%").await.is_err());
    assert!(DevTokenVerifier.verify("eyJhbGciOi.x.y").await.is_err());
}

#[test]
fn dev_mode_is_refused_in_production() {
    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }
    assert!(dev_mode_allowed_in(env(&[])).is_ok());
    assert!(dev_mode_allowed_in(env(&[("APP_ENV", "dev")])).is_ok());
    assert!(dev_mode_allowed_in(env(&[("APP_ENV", "prod")])).is_err());
    assert!(dev_mode_allowed_in(env(&[("APP_ENV", "Production")])).is_err());
    assert!(
        dev_mode_allowed_in(env(&[("AWS_EXECUTION_ENV", "AWS_Lambda_provided.al2023")])).is_err()
    );
    assert!(dev_mode_allowed_in(env(&[("AWS_LAMBDA_RUNTIME_API", "127.0.0.1:9001")])).is_err());
}
