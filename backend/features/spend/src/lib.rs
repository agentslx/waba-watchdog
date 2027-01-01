//! `spend` Lambda (product-only, ADR-0008): Rate Card, the pricing engine
//! (ticket 28) and Estimated Spend (ticket 29). Later: Meta-Reported Spend,
//! FX, Budgets, BSP Reconciliation.
//!
//! - Pricing engine: `domain::usecases::price_message::price_message`
//!   (pure) over `RateCardBook`, loaded with [`load_rate_cards`].
//! - Rate Card versions: CSVs in `rate_cards/` seeded at cold start
//!   ([`seed_rate_cards`]), operator uploads and history on the admin routes
//!   (`presentation::lambda_handler`, `AdminUser`, behind Cloudflare Access).
//! - Estimated Spend: `observation.message_status` events bill each message
//!   once (`domain::usecases::record_message_status`, pure state machine in
//!   `domain::usecases::bill_message`); user routes `/spend/today`,
//!   `/spend/days`, `/spend/breakdown` read the counters.
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventHandler;

use crate::data::builtin_rate_cards::BUILTIN_RATE_CARDS;
use crate::data::repository_impl::DbRateCards;
use crate::data::spend_store::{DbSpendStore, DirectoryInfo};
use crate::domain::entities::rate_card::RateCardBook;
use crate::domain::repositories::RepoError;
use crate::domain::usecases::rate_cards::{SeedError, load_book, seed_rate_cards as seed};
use crate::presentation::event_handlers::OnSpendEvent;
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Version status and upload times (tests: `FakeClock`).
    pub clock: SharedClock,
}

fn state(infra: &Infra) -> AppState {
    let db = infra.db.clone();
    AppState {
        rate_cards: Arc::new(DbRateCards::new(db.clone())),
        spend: Arc::new(DbSpendStore::new(db.clone())),
        workspaces: Arc::new(DirectoryInfo::new(db)),
        clock: infra.clock.clone(),
        verifier: infra.verifier.clone(),
    }
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    lambda_handler::router(state(&infra))
}

/// SNS handler: `observation.message_status` -> Estimated Spend.
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnSpendEvent {
        state: state(infra),
    })
}

/// The Lambda app (HTTP + SNS), as `main.rs` runs it.
pub fn runtime(infra: Infra) -> infra_runtime::App {
    let events = events(&infra);
    infra_runtime::App::new("spend", app(infra))
        .local_port(8086)
        .on_events(events)
}

/// Stores the repo Rate Card versions not stored yet ("loaded at deploy":
/// `main.rs` runs it at cold start). Idempotent; returns how many it added.
pub async fn seed_rate_cards(infra: &Infra) -> Result<usize, SeedError> {
    let repo = DbRateCards::new(infra.db.clone());
    seed(&repo, BUILTIN_RATE_CARDS, infra.clock.now()).await
}

/// Every stored Rate Card version, for the pricing engine.
pub async fn load_rate_cards(infra: &Infra) -> Result<RateCardBook, RepoError> {
    load_book(&DbRateCards::new(infra.db.clone())).await
}
