//! Seam-1 harness: the `workspace` router over an in-memory db and a fake
//! token verifier. Tokens below map to fixed users.
#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_db::Db;
use infra_event_bus::MemoryBus;
use infra_runtime::testing::send;
use serde_json::Value;
use shared_entities::flags::{FlagDef, FlagScope};
use workspace::Infra;

const FLAG: FlagDef = FlagDef {
    name: "basic_page",
    default: true,
    scope: FlagScope::Workspace,
    client_visible: true,
    costly: false,
};

/// The flag catalog of these tests (generic: not the product list).
pub static FLAGS: &[FlagDef] = &[
    FLAG,
    FlagDef {
        name: "ai_summary",
        default: false,
        costly: true,
        ..FLAG
    },
    FlagDef {
        name: "ops_only",
        client_visible: false,
        ..FLAG
    },
    FlagDef {
        name: "banner",
        default: false,
        scope: FlagScope::Global,
        ..FLAG
    },
];

/// 2027-01-01T10:00:00Z: the fake clock's start.
pub const T0: i64 = 1_798_797_600;

pub const ANN: &str = "token-ann";
pub const BEN: &str = "token-ben";
pub const UNVERIFIED: &str = "token-unverified";
pub const DISPOSABLE: &str = "token-disposable";

pub struct TestApp {
    pub db: Db,
    pub bus: MemoryBus,
    router: axum::Router,
    /// SNS entry point (`workspace::events`).
    pub events: Arc<dyn infra_event_bus::EventHandler>,
}

pub fn app() -> TestApp {
    let user =
        |id: &str, email: &str, verified: bool| User::new(UserId::new(id), email, verified, vec![]);
    let verifier = FakeTokenVerifier::new()
        .with(
            ANN,
            user(
                "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01",
                "ann@acme.example",
                true,
            ),
        )
        .with(
            BEN,
            user(
                "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02",
                "Ben@Agency.example",
                true,
            ),
        )
        .with(
            UNVERIFIED,
            user(
                "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0e01",
                "unv@acme.example",
                false,
            ),
        )
        .with(
            DISPOSABLE,
            user(
                "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0d01",
                "x@mailinator.com",
                true,
            ),
        );
    let clock: infra_clock::SharedClock = Arc::new(infra_clock::FakeClock::at(T0));
    let db = Db::memory().with_clock(clock.clone());
    let bus = MemoryBus::new();
    let infra = Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        bus: Arc::new(bus.clone()),
        clock,
        flags: Arc::new(
            infra_flags::Flags::new(db.clone(), FLAGS).with_ttl(std::time::Duration::ZERO),
        ),
    };
    let events = workspace::events(&infra);
    let router = workspace::app(infra);
    TestApp {
        db,
        bus,
        router,
        events,
    }
}

pub struct Res {
    pub status: u16,
    pub body: Value,
}

impl TestApp {
    pub async fn call(
        &self,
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
        let res = send(self.router.clone(), req).await;
        Res {
            status: res.status.as_u16(),
            body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
        }
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> Res {
        self.call("GET", path, token, None).await
    }

    pub async fn patch(&self, path: &str, token: Option<&str>, body: Value) -> Res {
        self.call("PATCH", path, token, Some(body)).await
    }

    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> Res {
        self.call("POST", path, token, Some(body)).await
    }
}
