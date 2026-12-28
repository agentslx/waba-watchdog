//! Seam-1 harness: the `alerts` Lambda (HTTP, SNS, schedule) over an
//! in-memory db, with the real `workspace` API on the same db (the owner
//! signs up through `GET /workspace`, sets a language with `PATCH
//! /workspace/me`) and a recording notifier. `channels_app()` adds fake
//! channel servers (wiremock): Slack, Discord and the Telegram Bot API, sent
//! to by the real notifier impls.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use infra_auth::testing::FakeTokenVerifier;
use infra_auth::{User, UserId};
use infra_cipher::Keyring;
use infra_clock::FakeClock;
use infra_db::Db;
use infra_event_bus::Envelope;
use infra_i18n::Catalog;
use infra_notifier::{
    ActionWebhook, ChannelKind, DiscordWebhook, Dispatcher, Notifier, RecordingNotifier, Secret,
    SlackWebhook, TelegramBot,
};
use infra_runtime::testing::{invoke_lambda, schedule_event, send, sns_event};
use serde_json::{Value, json};
use shared_entities::reclassification::{self, ReclassificationDetected};
use wiremock::MockServer;

use super::T0;

pub const OWNER: &str = "token-owner";
pub const OWNER_ID: &str = "8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c11";
pub const OWNER_EMAIL: &str = "owner@acme.example";
/// Signed in, never called `GET /workspace`.
pub const STRANGER: &str = "token-stranger";
pub const APP_URL: &str = "https://app.watchdog.example";
/// Operator (role admin, two-step verified).
pub const ADMIN: &str = "token-admin";
pub const ADMIN_EMAIL: &str = "op@watchdog.example";

pub const KEYRING: &str = "1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
pub const BOT_TOKEN: &str = "123456:FAKE-bot-token";
pub const BOT_USERNAME: &str = "WatchdogTestBot";

pub struct TestApp {
    pub db: Db,
    pub clock: FakeClock,
    /// Email sends (and every send in `app()`).
    pub notifier: Arc<RecordingNotifier>,
    pub infra: alerts::Infra,
    /// `channels_app()`: the fake Slack / Discord / Telegram server.
    pub chat: Option<Arc<MockServer>>,
}

pub struct Res {
    pub status: u16,
    pub body: Value,
}

fn owner() -> User {
    User::new(UserId::new(OWNER_ID), OWNER_EMAIL, true, vec![])
}

fn verifier() -> FakeTokenVerifier {
    FakeTokenVerifier::new()
        .with(OWNER, owner())
        .with(
            ADMIN,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0a01"),
                ADMIN_EMAIL,
                true,
                vec!["admin".into()],
            )
            .with_amr(&["email", "otp"])
            .with_mfa_enrolled(true),
        )
        .with(
            STRANGER,
            User::new(
                UserId::new("8f14e45f-ceea-4e7a-9d0b-1a2b3c4d0c99"),
                "new@acme.example",
                true,
                vec![],
            ),
        )
}

pub fn app() -> TestApp {
    let clock = FakeClock::at(T0);
    let db = Db::memory().with_clock(Arc::new(clock.clone()));
    let notifier = Arc::new(RecordingNotifier::new());
    let infra = alerts::Infra {
        db: db.clone(),
        verifier: Arc::new(verifier()),
        clock: Arc::new(clock.clone()),
        notifier: notifier.clone(),
        catalog: Arc::new(Catalog::embedded().unwrap()),
        app_url: APP_URL.into(),
        flags: Arc::new(
            infra_flags::Flags::new(db.clone(), shared_entities::flag_catalog::CATALOG)
                .with_ttl(Duration::ZERO),
        ),
        cipher: Arc::new(Keyring::parse(KEYRING).unwrap()),
        telegram: None,
        unchecked_webhook_urls: false,
    };
    TestApp {
        db,
        clock,
        notifier,
        infra,
        chat: None,
    }
}

/// The app with chat Channels against one fake server: Slack and Discord
/// webhooks are `<server>/services/..` and `<server>/api/webhooks/..`
/// (URL check relaxed for the fake), Telegram is the bot API at the same
/// server (`/bot<token>/..`), Action Webhooks post to any path on it.
/// Email stays on the recording notifier.
pub async fn channels_app() -> TestApp {
    let server = Arc::new(MockServer::start().await);
    let mut app = app();
    let http = infra_http::client(Duration::from_secs(2));
    let bot = Arc::new(
        TelegramBot::new(http.clone(), Secret::new(BOT_TOKEN)).with_api_base(server.uri()),
    );
    let email: Arc<dyn Notifier> = app.notifier.clone();
    app.infra.notifier = Arc::new(
        Dispatcher::new()
            .route(ChannelKind::Email, email)
            .route(
                ChannelKind::Slack,
                Arc::new(SlackWebhook::new(http.clone()).with_unchecked_urls()),
            )
            .route(
                ChannelKind::Discord,
                Arc::new(DiscordWebhook::new(http.clone()).with_unchecked_urls()),
            )
            .route(
                ChannelKind::ActionWebhook,
                Arc::new(ActionWebhook::new(http).with_unchecked_urls()),
            )
            .route(ChannelKind::Telegram, bot.clone()),
    );
    app.infra.telegram = Some(alerts::TelegramSetup {
        bot,
        username: BOT_USERNAME.into(),
    });
    app.infra.unchecked_webhook_urls = true;
    app.chat = Some(server);
    app
}

async fn call(
    router: axum::Router,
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
    let res = send(router, req).await;
    Res {
        status: res.status.as_u16(),
        body: serde_json::from_str(&res.body).unwrap_or(Value::String(res.body)),
    }
}

pub fn envelope(s: &ReclassificationDetected) -> Envelope {
    Envelope::new(
        reclassification::event_types::RECLASSIFICATION_DETECTED,
        reclassification::VERSION,
        s.detected_at,
        s,
    )
    .unwrap()
    .with_id(s.event_id())
    .workspace(&s.workspace_id)
}

impl TestApp {
    fn router(&self) -> axum::Router {
        alerts::app(self.infra.clone())
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> Res {
        call(self.router(), "GET", path, token, None).await
    }

    pub async fn post(&self, path: &str, token: Option<&str>) -> Res {
        call(self.router(), "POST", path, token, None).await
    }

    /// Any method with a JSON body (`POST`, `PATCH`, ...).
    pub async fn send_json(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Value,
    ) -> Res {
        call(self.router(), method, path, token, Some(body)).await
    }

    pub async fn delete(&self, path: &str, token: Option<&str>) -> Res {
        call(self.router(), "DELETE", path, token, None).await
    }

    pub fn server(&self) -> &MockServer {
        self.chat.as_deref().expect("channels_app()")
    }

    fn workspace_router(&self) -> axum::Router {
        workspace::app(workspace::Infra {
            db: self.db.clone(),
            verifier: Arc::new(verifier()),
            bus: Arc::new(infra_event_bus::MemoryBus::new()),
            clock: Arc::new(self.clock.clone()),
            flags: Arc::new(infra_flags::Flags::new(self.db.clone(), &[])),
        })
    }

    /// The owner signs up; returns the Workspace id.
    pub async fn sign_up(&self) -> String {
        let res = call(
            self.workspace_router(),
            "GET",
            "/workspace",
            Some(OWNER),
            None,
        )
        .await;
        assert_eq!(res.status, 200, "sign-up failed: {}", res.body);
        res.body["workspace"]["id"].as_str().unwrap().to_owned()
    }

    pub async fn set_language(&self, tag: &str) {
        let res = call(
            self.workspace_router(),
            "PATCH",
            "/workspace/me",
            Some(OWNER),
            Some(json!({ "language": tag })),
        )
        .await;
        assert_eq!(res.status, 200, "{}", res.body);
    }

    /// One SNS invocation of the Lambda (as AWS sends it).
    pub async fn deliver_sns(&self, e: &Envelope) {
        let lambda = alerts::runtime(self.infra.clone());
        invoke_lambda(&lambda, sns_event(std::slice::from_ref(e)))
            .await
            .expect("SNS event handled");
    }

    /// One scheduled run (`deliver-alerts`).
    pub async fn run_schedule(&self) {
        let lambda = alerts::runtime(self.infra.clone());
        invoke_lambda(&lambda, schedule_event("deliver-alerts"))
            .await
            .expect("schedule handled");
    }

    pub async fn set_flag(&self, name: &str, workspace_id: &str, enabled: Option<bool>) {
        infra_flags::FlagStore::new(self.db.clone())
            .set(
                name,
                &infra_flags::Scope::Workspace(workspace_id.to_owned()),
                enabled,
                T0,
                "op",
            )
            .await
            .unwrap();
    }
}
