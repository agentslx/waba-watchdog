//! Runs one feature (one Lambda) either as a local HTTP server or on AWS Lambda.
//!
//! The same axum `Router` is used in both places. The choice is made from the
//! environment: when `AWS_LAMBDA_RUNTIME_API` is set (real Lambda, or
//! `cargo lambda watch`), requests come through `lambda_http`; otherwise a plain
//! tokio listener serves on `HOST:PORT`.
//!
//! Extension point for non-HTTP events (SNS, EventBridge Scheduler): add
//! handler setters to [`App`] (e.g. `on_sns`, `on_schedule`). When any are set,
//! `run_on_lambda` must switch from `lambda_http::run` to `lambda_runtime` with
//! a dispatcher that inspects the payload and sends HTTP payloads to the router
//! and the other kinds to their handlers. Feature code keeps calling
//! `App::run`, so the switch stays inside this module.

#[cfg(feature = "testing")]
pub mod testing;

use axum::Router;
use axum::http::Request;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

pub type Error = Box<dyn std::error::Error + Send + Sync + 'static>;

/// One feature's entry point. Build it in `main.rs` and call [`App::run`].
pub struct App {
    name: &'static str,
    router: Router,
    local_port: u16,
}

impl App {
    pub fn new(name: &'static str, router: Router) -> Self {
        Self {
            name,
            router,
            local_port: 8080,
        }
    }

    /// Default port for the local server. `PORT` env overrides it.
    pub fn local_port(mut self, port: u16) -> Self {
        self.local_port = port;
        self
    }

    pub async fn run(self) -> Result<(), Error> {
        // One INFO log line per request (method, path, status, latency).
        // Path only: query strings can carry secrets (e.g. `hub.verify_token`).
        let router = self.router.layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request<_>| {
                    tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        );
        if on_lambda() {
            tracing::info!(app = self.name, "starting on AWS Lambda");
            lambda_http::run(router).await
        } else {
            let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());
            let port = match std::env::var("PORT") {
                Ok(port) => port.parse()?,
                Err(_) => self.local_port,
            };
            let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
            tracing::info!(app = self.name, addr = %listener.local_addr()?, "starting local server");
            axum::serve(listener, router).await?;
            Ok(())
        }
    }
}

/// True when running inside the Lambda runtime (or its local emulator).
pub fn on_lambda() -> bool {
    std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_some()
}
