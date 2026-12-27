//! Seam-1 harness: the `admin` router and the `workspace` router over one
//! in-memory db. Users sign up through the real `workspace` API (`GET
//! /workspace` provisions), so the admin lists what the workspace feature
//! actually writes. Tokens below map to fixed users.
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
use shared_entities::flags::{FlagDef, FlagScope};

const FLAG: FlagDef = FlagDef {
    name: "new_dashboard",
    default: false,
    scope: FlagScope::Workspace,
    client_visible: true,
    costly: false,
};

/// The flag catalog of these tests (generic: not the product list).
pub static FLAGS: &[FlagDef] = &[
    FLAG,
    FlagDef {
        name: "beta",
        ..FLAG
    },
    FlagDef {
        name: "basic",
        default: true,
        ..FLAG
    },
    FlagDef {
        name: "maintenance",
        scope: FlagScope::Global,
        client_visible: false,
        ..FLAG
    },
    FlagDef {
        name: "ai_summary",
        costly: true,
        ..FLAG
    },
    FlagDef { name: "f0", ..FLAG },
    FlagDef { name: "f1", ..FLAG },
    FlagDef { name: "f2", ..FLAG },
];

/// Platform admin (role `admin`).
pub const ADMIN: &str = "token-admin";
/// Admin who has not set up TOTP yet.
pub const ADMIN_WITHOUT_2FA: &str = "token-admin-no-2fa";
/// Admin with TOTP whose session skipped the second factor.
pub const ADMIN_NOT_VERIFIED: &str = "token-admin-not-verified";
/// Signed-in customer without the admin role.
pub const CUSTOMER: &str = "token-customer";

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    admin: Router,
    /// SNS entry point (`entitlements.changed` from billing).
    events: Arc<dyn infra_event_bus::EventHandler>,
}

pub fn app() -> TestApp {
    let verifier = FakeTokenVerifier::new()
        .with(
            ADMIN,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01"),
                "op@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            // Admin routes need a two-step verified session.
            .with_amr(&["email", "otp"])
            .with_mfa_enrolled(true),
        )
        .with(
            ADMIN_WITHOUT_2FA,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f02"),
                "new-op@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            .with_amr(&["email"]),
        )
        .with(
            ADMIN_NOT_VERIFIED,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f03"),
                "op3@watchdog.example",
                true,
                vec!["admin".to_owned()],
            )
            .with_amr(&["google"])
            .with_mfa_enrolled(true),
        )
        .with(
            CUSTOMER,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c11"),
                "cus@acme.example",
                true,
                vec![],
            ),
        );
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let infra = admin::Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        clock: Arc::new(clock.clone()),
        flag_catalog: FLAGS,
    };
    let events = admin::events(&infra);
    let admin = admin::app(infra);
    TestApp {
        db,
        clock,
        admin,
        events,
    }
}

/// 2027-01-01T10:00:00Z
pub const T0: i64 = 1_798_797_600;

pub struct Res {
    pub status: u16,
    pub body: Value,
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

impl TestApp {
    /// Delivers billing's `entitlements.changed` for `workspace_id`.
    pub async fn plan_changed(
        &self,
        workspace_id: &str,
        plan: shared_entities::entitlements::PlanId,
        trial_ends_at: Option<i64>,
        changed_at: i64,
    ) {
        use shared_entities::entitlements::{
            self as e, ChangeReason, Entitlements, EntitlementsChanged, Limit, Limits,
        };
        let change = EntitlementsChanged {
            workspace_id: workspace_id.to_owned(),
            plan,
            base_plan: plan,
            trial_ends_at,
            reason: ChangeReason::PlanChanged,
            entitlements: Entitlements {
                limits: Limits {
                    wabas: Limit::Unlimited,
                    phone_numbers: Limit::Unlimited,
                    monitored_spend_usd: Limit::Unlimited,
                    history_days: Limit::Unlimited,
                    llm_lints_per_month: Limit::Unlimited,
                    members: Limit::Unlimited,
                },
                features: vec![],
            },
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

    pub async fn get(&self, path: &str, token: Option<&str>) -> Res {
        call(&self.admin, "GET", path, token, None).await
    }

    pub async fn put(&self, path: &str, token: Option<&str>, body: Value) -> Res {
        call(&self.admin, "PUT", path, token, Some(body)).await
    }

    /// The `workspace` API as user `user_id` / `email` (token `token-<id>`).
    fn workspace_as(&self, user_id: &str, email: &str) -> (Router, String) {
        let token = format!("token-{user_id}");
        let verifier = FakeTokenVerifier::new()
            .with(&token, User::new(UserId::new(user_id), email, true, vec![]));
        let router = workspace::app(workspace::Infra {
            db: self.db.clone(),
            verifier: Arc::new(verifier),
            bus: Arc::new(infra_event_bus::MemoryBus::new()),
            clock: Arc::new(infra_clock::SystemClock),
            flags: Arc::new(infra_flags::Flags::new(self.db.clone(), &[])),
        });
        (router, token)
    }

    /// Signs `email` up through the `workspace` API; returns its Workspace id.
    pub async fn sign_up(&self, user_id: &str, email: &str) -> String {
        let (router, token) = self.workspace_as(user_id, email);
        let res = call(&router, "GET", "/workspace", Some(&token), None).await;
        assert_eq!(res.status, 200, "sign-up failed: {}", res.body);
        res.body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    /// Completes onboarding of the Workspace of `user_id` (signed up before).
    pub async fn complete_onboarding(&self, user_id: &str, email: &str) {
        let (router, token) = self.workspace_as(user_id, email);
        let body = json!({"onboarding_completed": true});
        let res = call(&router, "PATCH", "/workspace", Some(&token), Some(body)).await;
        assert_eq!(res.status, 200);
    }
}
