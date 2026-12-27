//! Runs one feature (one Lambda) either as a local HTTP server or on AWS Lambda.
//!
//! The same axum `Router` is used in both places. The choice is made from the
//! environment: when `AWS_LAMBDA_RUNTIME_API` is set (real Lambda, or
//! `cargo lambda watch`), requests come through `lambda_http`; otherwise a plain
//! tokio listener serves on `HOST:PORT`.
//!
//! Non-HTTP events: [`App::on_events`] registers an
//! [`infra_event_bus::EventHandler`]. On Lambda the app then runs a
//! dispatcher ([`lambda`]) that sends SNS events (bus envelopes) to the
//! handler and every other payload to the router, so one Lambda serves both.
//! Without a handler the HTTP path is exactly `lambda_http::run(router)`.
//! Locally there is no SNS: events reach a handler only through an
//! in-process `MemoryBus::subscribe`.
//!
//! Schedule events: [`App::on_schedule`] registers a [`ScheduleHandler`].
//! On Lambda the dispatcher sends EventBridge Scheduler invocations (target
//! input `{"schedule": "<job>"}`) and scheduled-rule events (`detail-type`
//! `Scheduled Event`, job = rule name) to it. Locally nothing fires on a
//! schedule; tests use `testing::invoke_lambda(&app, schedule_event(..))`.

pub mod dev_cors;
pub mod http;
mod lambda;
#[cfg(feature = "testing")]
pub mod testing;

use std::sync::Arc;

use async_trait::async_trait;
use axum::Router;
use axum::http::Request;
use infra_event_bus::{EventHandler, HandlerError};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

pub type Error = Box<dyn std::error::Error + Send + Sync + 'static>;

/// One feature's entry point. Build it in `main.rs` and call [`App::run`].
pub struct App {
    name: &'static str,
    router: Router,
    local_port: u16,
    events: Option<Arc<dyn EventHandler>>,
    schedule: Option<Arc<dyn ScheduleHandler>>,
}

/// One scheduled invocation. `name` says which job to run, so one Lambda
/// can own several schedules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEvent {
    pub name: String,
}

/// Runs scheduled jobs. Must be idempotent (a schedule can fire twice, and a
/// failed run is retried); returning `Err` fails the invocation.
#[async_trait]
pub trait ScheduleHandler: Send + Sync {
    async fn handle(&self, event: ScheduleEvent) -> Result<(), HandlerError>;
}

impl App {
    pub fn new(name: &'static str, router: Router) -> Self {
        Self {
            name,
            router,
            local_port: 8080,
            events: None,
            schedule: None,
        }
    }

    /// Default port for the local server. `PORT` env overrides it.
    pub fn local_port(mut self, port: u16) -> Self {
        self.local_port = port;
        self
    }

    /// Receives event-bus events (SNS subscription of this Lambda). The
    /// handler must be idempotent; returning `Err` makes SNS/Lambda retry.
    pub fn on_events(mut self, handler: Arc<dyn EventHandler>) -> Self {
        self.events = Some(handler);
        self
    }

    /// Receives schedule events (EventBridge Scheduler targets this Lambda).
    pub fn on_schedule(mut self, handler: Arc<dyn ScheduleHandler>) -> Self {
        self.schedule = Some(handler);
        self
    }

    /// Router with one INFO log line per request (method, path, status,
    /// latency). Path only: query strings can carry secrets.
    fn traced_router(&self) -> Router {
        self.router.clone().layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request<_>| {
                    tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
    }

    /// Lambda or local server (see the module docs). Locally,
    /// `DEV_CORS_ORIGINS` adds the dev-only CORS layer ([`dev_cors`]); it is
    /// refused on Lambda and with `APP_ENV=prod` (the edge owns CORS).
    pub async fn run(self) -> Result<(), Error> {
        let dev_cors = dev_cors::from_env()?;
        let router = self.traced_router();
        if on_lambda() {
            tracing::info!(
                app = self.name,
                events = self.events.is_some(),
                schedule = self.schedule.is_some(),
                "starting on AWS Lambda"
            );
            if self.events.is_none() && self.schedule.is_none() {
                lambda_http::run(router).await
            } else {
                lambda::run(router, self.events, self.schedule).await
            }
        } else {
            let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());
            let port = match std::env::var("PORT") {
                Ok(port) => port.parse()?,
                Err(_) => self.local_port,
            };
            let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
            tracing::info!(
                app = self.name,
                addr = %listener.local_addr()?,
                dev_cors = dev_cors.is_some(),
                "starting local server"
            );
            let router = match dev_cors {
                Some(cors) => router.layer(cors),
                None => router,
            };
            axum::serve(listener, router).await?;
            Ok(())
        }
    }
}

/// True when running inside the Lambda runtime (or its local emulator): the
/// same rule as [`infra_env::on_lambda`]. For "refuse local dev shortcuts"
/// checks use [`infra_env::deployed`] (also covers `APP_ENV=prod`).
pub fn on_lambda() -> bool {
    infra_env::on_lambda()
}
