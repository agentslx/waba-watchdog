//! Seam-1 harness: the `spend` Lambda over an in-memory db, a fake clock and
//! a fake token verifier, plus the real `workspace` API on the same db (so
//! tests create a Workspace with timezone/currency and the caller's token).
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_cipher::Keyring;
use infra_clock::FakeClock;
use infra_db::Db;
use infra_event_bus::{EventHandler, MemoryBus};
use infra_fx::FakeFx;
use infra_meta_graph::GraphClient;
use infra_runtime::testing::{TestResponse, send};
use serde_json::Value;
use spend::Infra;

/// Platform admin, two-step verified.
pub const ADMIN: &str = "token-admin";
/// Admin whose session skipped the second factor.
pub const ADMIN_NOT_VERIFIED: &str = "token-admin-not-verified";
/// Signed-in customer without the admin role.
pub const CUSTOMER: &str = "token-customer";
/// A second signed-in customer (another Workspace).
pub const CUSTOMER2: &str = "token-customer-2";
pub const ADMIN_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f01";
pub const ADMIN_EMAIL: &str = "op@watchdog.example";
pub const CUSTOMER_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f03";
pub const CUSTOMER2_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0f04";

/// 2026-12-27T00:00:00Z
pub const T0: i64 = 1_798_329_600;
/// Local-only fake cipher keyring (test only).
pub const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    pub infra: Infra,
    pub fx: FakeFx,
    /// Event bus for `budget.threshold_reached` and `frequency_cap.counted`
    /// signals.
    pub bus: MemoryBus,
    events: Arc<dyn EventHandler>,
    workspace_router: Router,
}

fn customer(token: &str, id: &str, email: &str) -> (String, User) {
    (
        token.to_owned(),
        User::new(UserId::new(id), email, true, vec![]),
    )
}

pub fn app() -> TestApp {
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let (t1, u1) = customer(CUSTOMER, CUSTOMER_ID, "ann@shop.example");
    let (t2, u2) = customer(CUSTOMER2, CUSTOMER2_ID, "bob@shop.example");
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
        .with(&t1, u1)
        .with(&t2, u2);
    let verifier: infra_auth::SharedVerifier = Arc::new(verifier);
    let fx = FakeFx::new();
    let bus = MemoryBus::new();
    let infra = Infra {
        db: db.clone(),
        verifier: verifier.clone(),
        clock: Arc::new(clock.clone()),
        book_cache: Default::default(),
        fx_rates: Arc::new(fx.clone()),
        cipher: Arc::new(Keyring::parse(TEST_KEYRING).unwrap()),
        graph: GraphClient::new(
            infra_http::client(infra_http::DEFAULT_TIMEOUT),
            "http://127.0.0.1:9",
        ),
        bus: Arc::new(bus.clone()),
        flags: Arc::new(infra_flags::Flags::new(
            db.clone(),
            shared_entities::flag_catalog::CATALOG,
        )),
    };
    let events = spend::events(&infra);
    let workspace_router = workspace::app(workspace::Infra {
        db: db.clone(),
        verifier,
        bus: Arc::new(infra_event_bus::MemoryBus::new()),
        clock: Arc::new(clock.clone()),
        flags: Arc::new(infra_flags::Flags::new(db.clone(), &[])),
    });
    TestApp {
        db,
        clock,
        infra,
        fx,
        bus,
        events,
        workspace_router,
    }
}

impl TestApp {
    pub fn router(&self) -> Router {
        spend::app(self.infra.clone())
    }

    /// The SNS event handler of the Lambda.
    pub fn events(&self) -> Arc<dyn EventHandler> {
        self.events.clone()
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

    pub async fn put(&self, token: Option<&str>, uri: &str, body: &Value) -> TestResponse {
        let mut req = Request::put(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        send(
            self.router(),
            req.body(Body::from(body.to_string())).unwrap(),
        )
        .await
    }

    pub async fn patch(&self, token: Option<&str>, uri: &str, body: &Value) -> TestResponse {
        let mut req = Request::patch(uri).header("content-type", "application/json");
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        send(
            self.router(),
            req.body(Body::from(body.to_string())).unwrap(),
        )
        .await
    }

    /// Signs the customer up through the `workspace` API; returns the Workspace id.
    pub async fn sign_up(&self) -> String {
        self.sign_up_as(CUSTOMER).await
    }

    pub async fn sign_up_as(&self, token: &str) -> String {
        let req = Request::get("/workspace")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let res = send(self.workspace_router.clone(), req).await;
        assert_eq!(res.status.as_u16(), 200, "sign-up failed: {}", res.body);
        let body: Value = serde_json::from_str(&res.body).unwrap();
        body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    /// Sets the Workspace timezone/currency through the `workspace` API.
    pub async fn set_workspace(&self, token: &str, timezone: &str, currency: &str) {
        let req = Request::patch("/workspace")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "timezone": timezone, "currency": currency }).to_string(),
            ))
            .unwrap();
        let res = send(self.workspace_router.clone(), req).await;
        assert_eq!(res.status.as_u16(), 200, "patch failed: {}", res.body);
    }

    /// Delivers one SNS event to the Lambda's event handler (`Err` = SNS
    /// would retry).
    pub async fn deliver(
        &self,
        envelope: infra_event_bus::Envelope,
    ) -> Result<(), infra_event_bus::HandlerError> {
        self.events.handle(envelope).await
    }
}

pub fn json(r: &TestResponse) -> Value {
    serde_json::from_str(&r.body).unwrap_or_else(|_| panic!("not JSON: {}", r.body))
}
