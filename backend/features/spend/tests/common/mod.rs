//! Seam-1 harness: the `spend` Lambda over an in-memory db, a fake clock
//! and a fake token verifier.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_clock::FakeClock;
use infra_db::Db;
use infra_runtime::testing::{TestResponse, send};
use serde_json::Value;
use spend::Infra;

/// Platform admin, two-step verified.
pub const ADMIN: &str = "token-admin";
/// Admin whose session skipped the second factor.
pub const ADMIN_NOT_VERIFIED: &str = "token-admin-not-verified";
/// Signed-in customer without the admin role.
pub const CUSTOMER: &str = "token-customer";
pub const ADMIN_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01";
pub const ADMIN_EMAIL: &str = "op@watchdog.example";

/// 2026-12-27T00:00:00Z
pub const T0: i64 = 1_798_329_600;

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    pub infra: Infra,
}

pub fn app() -> TestApp {
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let verifier = FakeTokenVerifier::new()
        .with(
            ADMIN,
            User::new(
                UserId::new(ADMIN_ID),
                ADMIN_EMAIL,
                true,
                vec!["admin".to_owned()],
            )
            .with_amr(&["email", "otp"])
            .with_mfa_enrolled(true),
        )
        .with(
            ADMIN_NOT_VERIFIED,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f02"),
                "op2@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            .with_amr(&["email"])
            .with_mfa_enrolled(true),
        )
        .with(
            CUSTOMER,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f03"),
                "ann@shop.example",
                true,
                vec![],
            ),
        );
    let infra = Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        clock: Arc::new(clock.clone()),
    };
    TestApp { db, clock, infra }
}

impl TestApp {
    pub fn router(&self) -> Router {
        spend::app(self.infra.clone())
    }

    pub async fn get(&self, token: Option<&str>, uri: &str) -> TestResponse {
        let mut req = Request::get(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        send(self.router(), req.body(Body::empty()).unwrap()).await
    }

    pub async fn post(&self, token: Option<&str>, uri: &str, body: &Value) -> TestResponse {
        let mut req = Request::post(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        send(
            self.router(),
            req.body(Body::from(body.to_string())).unwrap(),
        )
        .await
    }
}

pub fn json(r: &TestResponse) -> Value {
    serde_json::from_str(&r.body).unwrap_or_else(|_| panic!("not JSON: {}", r.body))
}
