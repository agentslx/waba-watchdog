//! `admin` Lambda: operator APIs (Workspaces and users). Every route needs
//! the platform `admin` role (`role` claim of our access token, `AdminUser`). In AWS it
//! also sits behind Cloudflare Access (design.md section 2).
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderValue, Method, header};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;
use crate::data::repository_impl::WorkspaceDirectory;
use crate::presentation::lambda_handler::{self, AppState};

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(config: Config) -> Router {
    let state = AppState {
        directory: Arc::new(WorkspaceDirectory::new(config.db)),
        verifier: config.verifier,
    };
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .max_age(Duration::from_secs(600));
    lambda_handler::router(state).layer(cors)
}
