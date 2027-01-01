//! Seam-1 harness: the `templates` router over an in-memory db, plus the
//! real `workspace` API on the same db (users sign up through `GET
//! /workspace`, so the caller's Workspace is what `workspace` writes) and
//! the SNS entry point for billing's `entitlements.changed`.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_clock::FakeClock;
use infra_db::Db;
use infra_event_bus::{Filter, MemoryBus};
use infra_runtime::testing::{invoke_lambda, schedule_event, send};
use serde_json::{Value, json};
use shared_entities::entitlements::{
    self as e, ChangeReason, Entitlements, EntitlementsChanged, Feature, Limit, Limits, PlanId,
};
use shared_entities::flag_catalog::{AI_LINT, CATALOG, LINT_RULES};
use shared_entities::flags::{FlagDef, FlagScope};
use shared_entities::lint;
use templates::data::datasources::llm_datasource::LlmSettings;

/// Signed-in customer (signs up in tests that need a Workspace).
pub const CUSTOMER: &str = "token-customer";
pub const CUSTOMER_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c11";
/// Signed in, never called `GET /workspace`.
pub const STRANGER: &str = "token-stranger";
/// Platform admin with a two-step verified session.
pub const ADMIN: &str = "token-admin";
/// Test-only keyring (fake key material).
pub const TEST_KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

pub fn test_cipher() -> Arc<dyn infra_cipher::Cipher> {
    Arc::new(infra_cipher::Keyring::parse(TEST_KEYRING).unwrap())
}

/// 2027-01-15T10:00:00Z
pub const T0: i64 = 1_800_007_200;

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    /// Every published event; runs the AI Lint jobs inline unless built
    /// with `run_jobs: false`.
    pub bus: MemoryBus,
    pub infra: templates::Infra,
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
    app_with(None, true)
}

/// The product catalog, but with AI Lint on by default, so AI tests need no
/// override (gate tests use [`app_with_flags`] with [`CATALOG`]).
static AI_ON: &[FlagDef] = &[
    FlagDef {
        name: LINT_RULES,
        default: true,
        scope: FlagScope::Workspace,
        client_visible: true,
        costly: false,
    },
    FlagDef {
        name: AI_LINT,
        default: true,
        scope: FlagScope::Workspace,
        client_visible: true,
        costly: false,
    },
];

/// The real product flag catalog (AI Lint off by default).
pub fn product_flags() -> &'static [FlagDef] {
    CATALOG
}

/// The fake model's settings: an OpenAI-compatible server at `base_url`.
pub fn llm(base_url: &str) -> LlmSettings {
    LlmSettings {
        base_url: base_url.to_owned(),
        model: "fake-cheap-model".to_owned(),
        api_key: "fake-llm-key".to_owned(),
        json_schema: true,
        timeout: Duration::from_secs(2),
        max_tokens: 800,
    }
}

/// `llm`: the model (None = AI Lint unavailable). `run_jobs`: deliver the
/// AI Lint job events inline (as SNS would, later).
pub fn app_with(llm: Option<LlmSettings>, run_jobs: bool) -> TestApp {
    app_with_flags(llm, run_jobs, AI_ON)
}

/// Like [`app_with`], over the flag catalog `flags` (uncached reader).
pub fn app_with_flags(
    llm: Option<LlmSettings>,
    run_jobs: bool,
    flags: &'static [FlagDef],
) -> TestApp {
    let graph = infra_meta_graph::GraphClient::new(
        infra_http::client(Duration::from_secs(5)),
        "http://127.0.0.1:9",
    );
    app_with_graph(llm, run_jobs, flags, graph)
}

/// As [`app_with_flags`], with a Graph client (a fake Meta server for
/// template analytics tests).
pub fn app_with_graph(
    llm: Option<LlmSettings>,
    run_jobs: bool,
    flags: &'static [FlagDef],
    graph: infra_meta_graph::GraphClient,
) -> TestApp {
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
    let bus = MemoryBus::new();
    let infra = templates::Infra {
        db: db.clone(),
        verifier: Arc::new(verifier),
        clock: Arc::new(clock.clone()),
        bus: Arc::new(bus.clone()),
        llm,
        http: infra_http::client(Duration::from_secs(5)),
        flags: Arc::new(infra_flags::Flags::new(db.clone(), flags).with_ttl(Duration::ZERO)),
        graph,
        cipher: test_cipher(),
    };
    let events = templates::events(&infra);
    if run_jobs {
        bus.subscribe(
            Filter::event_types([
                lint::event_types::LINT_REVIEW_REQUESTED,
                shared_entities::appeal_pack::event_types::APPEAL_DRAFT_REQUESTED,
            ]),
            events.clone(),
        );
    }
    TestApp {
        router: templates::app(infra.clone()),
        infra,
        db,
        clock,
        bus,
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

/// Plan-like Entitlements: `lint` on or off, no AI Lints.
pub fn entitlements(lint: bool) -> Entitlements {
    entitlements_with_ai(lint, Limit::Count(0))
}

/// Plan-like Entitlements with `llm_lints_per_month`.
pub fn entitlements_with_ai(lint: bool, ai: Limit) -> Entitlements {
    Entitlements {
        limits: Limits {
            wabas: Limit::Count(1),
            phone_numbers: Limit::Count(1),
            monitored_spend_usd: Limit::Count(300),
            history_days: Limit::Count(7),
            llm_lints_per_month: ai,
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
            flags: Arc::new(infra_flags::Flags::new(self.db.clone(), &[])),
        });
        let res = call(&router, "GET", "/workspace", Some(CUSTOMER), None).await;
        assert_eq!(res.status, 200, "sign-up failed: {}", res.body);
        res.body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    /// Sets (`Some`) or clears a feature flag value, as the admin portal does.
    pub async fn set_flag(&self, name: &str, workspace_id: Option<&str>, enabled: Option<bool>) {
        let scope = match workspace_id {
            Some(ws) => infra_flags::Scope::Workspace(ws.to_owned()),
            None => infra_flags::Scope::Global,
        };
        infra_flags::FlagStore::new(self.db.clone())
            .set(name, &scope, enabled, T0, "op")
            .await
            .unwrap();
    }

    /// Delivers the queued AI Lint jobs again (an SNS redelivery, or the
    /// first delivery when built with `run_jobs: false`).
    pub async fn deliver_jobs(&self) {
        for e in self
            .bus
            .published_of(lint::event_types::LINT_REVIEW_REQUESTED)
        {
            self.events.handle(e).await.unwrap();
        }
    }

    /// Runs one scheduled job of the `templates` Lambda.
    pub async fn run_job(&self, name: &str) {
        let app = infra_runtime::App::new("templates", templates::app(self.infra.clone()))
            .on_schedule(templates::jobs(&self.infra));
        invoke_lambda(&app, schedule_event(name))
            .await
            .expect("job runs");
    }

    /// Delivers one SNS event to the Lambda's event handler (`Err` = SNS
    /// would retry).
    pub async fn deliver(
        &self,
        envelope: infra_event_bus::Envelope,
    ) -> Result<(), infra_event_bus::HandlerError> {
        self.events.handle(envelope).await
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
