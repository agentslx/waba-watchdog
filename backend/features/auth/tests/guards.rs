//! Seam 1: CSRF guard, rate limits, email delivery failure, admin role command.

mod common;

use std::sync::Arc;

use auth::domain::repositories::CodeMailer;
use auth::domain::usecases::set_admin::set_admin;
use common::{Opts, T0, app};
use infra_notifier::DeliveryError;
use serde_json::json;

const PATHS: [&str; 5] = [
    "/auth/request-code",
    "/auth/verify-code",
    "/auth/refresh",
    "/auth/logout",
    "/auth/logout-all",
];

#[tokio::test]
async fn every_route_needs_the_csrf_header_and_an_allowed_origin() {
    let app = app();
    let (_, cookie) = app.sign_in("ann@acme.example").await;
    let body = json!({"email": "ann@acme.example", "code": "123456"});
    let cases = [
        Opts {
            requested_with: false,
            ..Opts::default()
        },
        Opts {
            origin: None,
            ..Opts::default()
        },
        Opts {
            origin: Some("https://evil.example"),
            ..Opts::default()
        },
    ];
    for path in PATHS {
        for opts in &cases {
            let opts = Opts {
                cookie: Some(cookie.clone()),
                ..opts.clone()
            };
            let res = app.post_with(path, Some(body.clone()), opts).await;
            assert_eq!(res.status, 403, "{path}");
            assert_eq!(res.body, json!({"code": "csrf_rejected"}));
            assert!(res.set_cookie.is_none());
        }
    }
    // The session survived the rejected calls.
    assert_eq!(app.with_cookie("/auth/refresh", &cookie).await.status, 200);
}

#[tokio::test]
async fn admin_origin_is_allowed_too() {
    let app = app();
    let opts = Opts {
        origin: Some("http://localhost:5173"),
        ..Opts::default()
    };
    let res = app
        .post_with(
            "/auth/request-code",
            Some(json!({"email": "op@watchdog.example"})),
            opts,
        )
        .await;
    assert_eq!(res.status, 202);
}

#[tokio::test]
async fn codes_per_email_are_rate_limited() {
    let app = app();
    for _ in 0..5 {
        assert_eq!(app.request_code("ann@acme.example").await.status, 202);
    }
    let res = app.request_code("ann@acme.example").await;
    assert_eq!(res.status, 429);
    assert_eq!(res.body, json!({"code": "rate_limited"}));
    let retry: i64 = res.retry_after.unwrap().parse().unwrap();
    assert!(retry > 0 && retry <= 3600);
    assert_eq!(app.mails_to("ann@acme.example").len(), 5);
    // Other emails are not affected; the window ends.
    assert_eq!(app.request_code("ben@acme.example").await.status, 202);
    app.clock.advance(retry);
    assert_eq!(app.request_code("ann@acme.example").await.status, 202);
}

#[tokio::test]
async fn codes_per_ip_are_rate_limited() {
    let app = app();
    for i in 0..20 {
        let res = app.request_code(&format!("u{i}@acme.example")).await;
        assert_eq!(res.status, 202);
    }
    let res = app.request_code("u21@acme.example").await;
    assert_eq!(res.status, 429);
    // Another client IP still gets codes.
    let other = Opts {
        ip: "198.51.100.9",
        ..Opts::default()
    };
    let res = app
        .post_with(
            "/auth/request-code",
            Some(json!({"email": "u21@acme.example"})),
            other,
        )
        .await;
    assert_eq!(res.status, 202);
}

/// The client IP is the edge's `X-Edge-Client-Ip` only. `X-Forwarded-For`
/// is ignored, so a value a client or the AWS front end puts there cannot
/// move a caller to another bucket.
#[tokio::test]
async fn the_ip_limit_keys_on_the_edge_client_ip_header_only() {
    let app = app();
    for i in 0..20 {
        let opts = Opts {
            forwarded_for: Some(format!("192.0.2.{i}")),
            ..Opts::default()
        };
        let res = app
            .post_with(
                "/auth/request-code",
                Some(json!({"email": format!("u{i}@acme.example")})),
                opts,
            )
            .await;
        assert_eq!(res.status, 202);
    }
    let opts = Opts {
        forwarded_for: Some("192.0.2.99".to_owned()),
        ..Opts::default()
    };
    let res = app
        .post_with(
            "/auth/request-code",
            Some(json!({"email": "u21@acme.example"})),
            opts,
        )
        .await;
    assert_eq!(res.status, 429);
}

#[tokio::test]
async fn code_entries_per_ip_are_rate_limited() {
    let app = app();
    // 30 entries spread over many emails (each below its own attempt limit).
    for i in 0..30 {
        let res = app.verify(&format!("u{i}@acme.example"), "123456").await;
        assert_eq!(res.status, 401);
    }
    let res = app.verify("u31@acme.example", "123456").await;
    assert_eq!(res.status, 429);
    assert_eq!(res.body, json!({"code": "rate_limited"}));
    assert!(res.retry_after.is_some());
}

#[tokio::test]
async fn failed_email_delivery_is_503() {
    let app = app();
    app.mail
        .fail_next(DeliveryError::retryable("SES throttled"));
    let res = app.request_code("ann@acme.example").await;
    assert_eq!(res.status, 503);
    assert_eq!(res.body, json!({"code": "email_unavailable"}));
}

struct NoMail;

#[async_trait::async_trait]
impl CodeMailer for NoMail {
    async fn send_code(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<(), auth::domain::repositories::MailError> {
        unreachable!()
    }
}

#[tokio::test]
async fn make_admin_grants_the_role_for_the_next_sign_in() {
    let app = app();
    let ports = auth::ports(
        app.db.clone(),
        infra_auth::jwt::AccessTokenSigner::new(
            infra_auth::jwt::SigningKey::parse(
                "t1:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C",
            )
            .unwrap(),
            common::ISSUER,
            common::AUDIENCE,
            900,
        ),
        Arc::new(
            auth::data::crypto::RealCrypto::new(b"fake-code-key-for-tests-only-32b".to_vec())
                .unwrap(),
        ),
        Arc::new(
            infra_cipher::Keyring::parse("1:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=").unwrap(),
        ),
        Arc::new(NoMail),
        Default::default(),
    );
    // Before the first sign-in: the user is created with the role.
    let user = set_admin(&ports, " Op@Watchdog.example", true, T0)
        .await
        .unwrap();
    assert_eq!(user.roles, vec!["admin".to_owned()]);
    let (res, _) = app.sign_in("op@watchdog.example").await;
    assert_eq!(res.body["new_user"], false);
    assert_eq!(res.body["user"]["id"], user.id.as_str());
    assert_eq!(res.body["user"]["roles"], json!(["admin"]));

    // Idempotent, and removable.
    set_admin(&ports, "op@watchdog.example", true, T0)
        .await
        .unwrap();
    let removed = set_admin(&ports, "op@watchdog.example", false, T0)
        .await
        .unwrap();
    assert!(removed.roles.is_empty());
    app.clock.advance(3600);
    let (res, _) = app.sign_in("op@watchdog.example").await;
    assert_eq!(res.body["user"]["roles"], json!([]));
}
