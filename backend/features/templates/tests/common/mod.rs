//! Seam-1 harness: the `templates` router over an in-memory db, plus the
//! real `workspace` API on the same db (users sign up through `GET
//! /workspace`, so the caller's Workspace is what `workspace` writes) and
//! the SNS entry point for billing's `entitlements.changed`.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_clock::FakeClock;
use infra_db::Db;
use infra_runtime::testing::send;
use serde_json::{Value, json};
use shared_entities::entitlements::{
    self as e, ChangeReason, Entitlements, EntitlementsChanged, Feature, Limit, Limits, PlanId,
};

/// Signed-in customer (signs up in tests that need a Workspace).
pub const CUSTOMER: &str = "token-customer";
pub const CUSTOMER_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c11";
/// Signed in, never called `GET /workspace`.
pub const STRANGER: &str = "token-stranger";
/// Platform admin with a two-step verified session.
pub const ADMIN: &str = "token-admin";

/// 2027-01-15T10:00:00Z
pub const T0: i64 = 1_800_007_200;

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    router: Router,
    events: Arc<dyn infra_event_bus::EventHandler>,
}

pub struct Res {
    pub status: u16,
    pub body: Value,
}

fn customer() -> User {
    User::new(UserId::new(CUSTOMER_ID), "cus@acme.example", true, vec![])
}

pub fn app() -> TestApp {
    let verifier = FakeTokenVerifier::new()
        .with(CUSTOMER, customer())
        .with(
            STRANGER,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c99"),
                "new@acme.example",
                true,
                vec![],
            ),
        )
        .with(
            ADMIN,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01"),
                "op@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            .with_amr(&["email", "otp"])
            .with_mfa_enrolled(true),
        );
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let infra = templates::Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        clock: Arc::new(clock.clone()),
    };
    let events = templates::events(&infra);
    TestApp {
        router: templates::app(infra),
        db,
        clock,
        events,
    }
}

async fn call(
    router: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Res {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = send(router.clone(), req).await;
    Res {
        status: res.status.as_u16(),
        body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
    }
}

/// Plan-like Entitlements: `lint` on or off.
pub fn entitlements(lint: bool) -> Entitlements {
    Entitlements {
        limits: Limits {
            wabas: Limit::Count(1),
            phone_numbers: Limit::Count(1),
            monitored_spend_usd: Limit::Count(300),
            history_days: Limit::Count(7),
            llm_lints_per_month: Limit::Count(0),
            members: Limit::Count(1),
        },
        features: if lint { vec![Feature::Lint] } else { vec![] },
    }
}

impl TestApp {
    pub async fn get(&self, path: &str, token: Option<&str>) -> Res {
        call(&self.router, "GET", path, token, None).await
    }

    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> Res {
        call(&self.router, "POST", path, token, Some(body)).await
    }

    pub async fn put(&self, path: &str, token: Option<&str>, body: Value) -> Res {
        call(&self.router, "PUT", path, token, Some(body)).await
    }

    pub async fn delete(&self, path: &str, token: Option<&str>) -> Res {
        call(&self.router, "DELETE", path, token, None).await
    }

    /// Signs the customer up through the `workspace` API; returns the Workspace id.
    pub async fn sign_up(&self) -> String {
        let verifier = FakeTokenVerifier::new().with(CUSTOMER, customer());
        let router = workspace::app(workspace::Infra {
            db: self.db.clone(),
            verifier: Arc::new(verifier),
            bus: Arc::new(infra_event_bus::MemoryBus::new()),
            clock: Arc::new(self.clock.clone()),
        });
        let res = call(&router, "GET", "/workspace", Some(CUSTOMER), None).await;
        assert_eq!(res.status, 200, "sign-up failed: {}", res.body);
        res.body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    /// Delivers billing's `entitlements.changed` for `workspace_id`.
    pub async fn entitlements_changed(
        &self,
        workspace_id: &str,
        entitlements: Entitlements,
        changed_at: i64,
    ) {
        let change = EntitlementsChanged {
            workspace_id: workspace_id.to_owned(),
            plan: PlanId::Free,
            base_plan: PlanId::Free,
            trial_ends_at: None,
            reason: ChangeReason::PlanChanged,
            entitlements,
            changed_at,
        };
        let envelope = infra_event_bus::Envelope::new(
            e::event_types::ENTITLEMENTS_CHANGED,
            e::VERSION,
            changed_at,
            &change,
        )
        .unwrap()
        .workspace(workspace_id);
        self.events.handle(envelope).await.unwrap();
    }
}

/// A Lint request body.
pub fn lint_body(language: &str, body: &str, samples: Value) -> Value {
    json!({"language": language, "draft": {"body": body}, "samples": samples})
}
