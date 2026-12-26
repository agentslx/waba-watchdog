//! `ingest` Lambda: receives Meta webhooks (no user auth).
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;

use crate::config::Config;
use crate::data::repository_impl::ConfiguredVerifyTokenRepository;
use crate::presentation::lambda_handler::{self, AppState};

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(config: Config) -> Router {
    let state = AppState {
        verify_tokens: Arc::new(ConfiguredVerifyTokenRepository::new(config.verify_token)),
    };
    lambda_handler::router(state)
}
