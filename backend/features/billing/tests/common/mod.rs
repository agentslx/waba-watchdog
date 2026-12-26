//! Seam-1 harness: the `billing` Lambda over an in-memory db, an in-memory
//! bus, a fake clock, a fake token verifier and a fake `workspace` API
//! (wiremock) that answers `GET /workspace` for the caller.
#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use billing::config::Config;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_clock::{DAY, FakeClock};
use infra_db::Db;
use infra_event_bus::{Envelope, MemoryBus};
use infra_runtime::testing::{invoke_lambda, schedule_event, send, sns_event};
use serde_json::{Value, json};
use shared_entities::workspace::{VERSION, WorkspaceCreated, event_types};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const ANN: &str = "token-ann";
pub const BEN: &str = "token-ben";
pub const INTERNAL_TOKEN: &str = "fake-internal-token";

/// 2027-01-01T00:00:00Z
pub const T0: i64 = 1_798_761_600;

pub struct TestApp {
    pub db: Db,
    pub bus: MemoryBus,
    pub clock: FakeClock,
    pub workspace_api: MockServer,
    billing: billing::Billing,
}

pub async fn app() -> TestApp {
    let user = |id: &str, email: &str| User::new(UserId::new(id), email, true, vec![]);
    let verifier = FakeTokenVerifier::new()
        .with(
            ANN,
            user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01", "ann@acme.example"),
        )
        .with(
            BEN,
            user("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0b02", "ben@agency.example"),
        );
    let db = Db::memory();
    let bus = MemoryBus::new();
    let clock = FakeClock::at(T0);
    let workspace_api = MockServer::start().await;
    let billing = billing::app(Config {
        db: db.clone(),
        verifier: Arc::new(verifier),
        bus: Arc::new(bus.clone()),
        clock: Arc::new(clock.clone()),
        workspace_api_url: workspace_api.uri(),
        internal_token: Some(INTERNAL_TOKEN.to_owned()),
        cors_origins: vec!["http://localhost:3000".to_owned()],
    });
    TestApp {
        db,
        bus,
        clock,
        workspace_api,
        billing,
    }
}

pub struct Res {
    pub status: u16,
    pub body: Value,
}

impl TestApp {
    /// The fake `workspace` API knows `token`'s Workspace.
    pub async fn workspace_of(&self, token: &str, workspace_id: &str, created_at: i64) {
        Mock::given(method("GET"))
            .and(path("/workspace"))
            .and(header("authorization", format!("Bearer {token}").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "user": {"id": "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0e99", "email": "x@acme.example", "language": null, "is_admin": false},
                "member": {"role": "owner"},
                "workspace": {
                    "id": workspace_id, "timezone": "UTC", "currency": "USD",
                    "onboarding_completed": true, "created_at": created_at
                }
            })))
            .mount(&self.workspace_api)
            .await;
    }

    /// The fake `workspace` API answers `token` with an error.
    pub async fn workspace_refuses(&self, token: &str, status: u16, code: &str) {
        Mock::given(method("GET"))
            .and(path("/workspace"))
            .and(header("authorization", format!("Bearer {token}").as_str()))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({ "code": code })))
            .mount(&self.workspace_api)
            .await;
    }

    pub async fn get(&self, uri: &str, headers: &[(&str, &str)]) -> Res {
        let mut req = Request::builder().method("GET").uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let res = send(self.billing.router(), req.body(Body::empty()).unwrap()).await;
        Res {
            status: res.status.as_u16(),
            body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
        }
    }

    /// `GET /billing` as the user with `token`.
    pub async fn billing(&self, token: &str) -> Res {
        self.get("/billing", &[("authorization", &format!("Bearer {token}"))])
            .await
    }

    /// Internal read of a Workspace's Plan and Entitlements.
    pub async fn internal(&self, workspace_id: &str, token: Option<&str>) -> Res {
        let uri = format!("/billing/internal/workspaces/{workspace_id}");
        match token {
            Some(t) => self.get(&uri, &[("x-internal-token", t)]).await,
            None => self.get(&uri, &[]).await,
        }
    }

    /// Delivers `workspace.created` as SNS does (Lambda event).
    pub async fn deliver_workspace_created(&self, workspace_id: &str, created_at: i64) {
        let payload = WorkspaceCreated {
            workspace_id: workspace_id.to_owned(),
            owner_user_id: "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01".to_owned(),
            created_at,
        };
        let envelope = Envelope::new(
            event_types::WORKSPACE_CREATED,
            VERSION,
            created_at,
            &payload,
        )
        .unwrap()
        .with_id(format!("workspace.created:{workspace_id}"))
        .workspace(workspace_id);
        self.lambda(sns_event(&[envelope])).await.unwrap();
    }

    /// Fires the trial-expiry schedule.
    pub async fn run_trial_expiry(&self) {
        self.lambda(schedule_event(billing::END_EXPIRED_TRIALS_JOB))
            .await
            .unwrap();
    }

    pub async fn lambda(&self, payload: Value) -> Result<Value, infra_runtime::Error> {
        invoke_lambda(&self.billing.lambda(), payload).await
    }

    pub fn days(&self, n: i64) {
        self.clock.advance(n * DAY);
    }
}
