//! `spend` Lambda (product-only, ADR-0008): Rate Card, the pricing engine
//! (ticket 28), Estimated Spend (ticket 29) and Meta-Reported Spend /
//! `pricing_analytics` polling with daily reconcile (ticket 31). Later: FX,
//! Budgets, BSP Reconciliation.
//!
//! - Pricing engine: `domain::usecases::price_message::price_message`
//!   (pure) over `RateCardBook`, loaded with [`load_rate_cards`].
//! - Rate Card versions: CSVs in `rate_cards/` seeded at cold start
//!   ([`seed_rate_cards`]), operator uploads and history on the admin routes
//!   (`presentation::lambda_handler`, `AdminUser`, behind Cloudflare Access).
//! - Estimated Spend: `observation.message_status` events bill each message
//!   once (`domain::usecases::record_message_status`, pure state machine in
//!   `domain::usecases::bill_message`); user routes `/spend/today`,
//!   `/spend/days`, `/spend/breakdown`, `/spend/reconcile` read the counters.
//! - `pricing_analytics` poll (schedule `poll-pricing-analytics`, every 30
//!   min): Polling-only WABAs get Meta-Reported Spend + Estimated Spend from
//!   volume x Rate Card; push-mode WABAs reconcile daily.
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, repository traits)
//! <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use axum::Router;
use infra_auth::SharedVerifier;
use infra_cipher::Cipher;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::EventHandler;
use infra_meta_graph::GraphClient;

use crate::data::builtin_rate_cards::BUILTIN_RATE_CARDS;
use crate::data::graph_pricing::GraphPricing;
use crate::data::pricing_store::DbPricingStore;
use crate::data::pricing_targets::DbPricingTargets;
use crate::data::repository_impl::DbRateCards;
use crate::data::spend_store::{DbSpendStore, DirectoryInfo};
use crate::domain::entities::rate_card::RateCardBook;
use crate::domain::repositories::RepoError;
use crate::domain::usecases::rate_cards::{SeedError, load_book, seed_rate_cards as seed};
use crate::presentation::event_handlers::OnSpendEvent;
use crate::presentation::lambda_handler::{self, AppState};
use crate::presentation::schedule_handler::Jobs;

/// Short-lived cache of the stored Rate Card versions, shared by the HTTP
/// routes and the SNS handler. An operator upload or a seed clears it.
#[derive(Clone, Default)]
pub struct RateCardBookCache {
    inner: Arc<RwLock<CacheInner>>,
}

#[derive(Default)]
struct CacheInner {
    generation: u64,
    entry: Option<(Instant, RateCardBook)>,
}

impl RateCardBookCache {
    /// The cached book when it is still fresh.
    pub fn get(&self, ttl: Duration) -> Option<RateCardBook> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard
            .entry
            .as_ref()
            .filter(|(at, _)| at.elapsed() < ttl)
            .map(|(_, book)| book.clone())
    }

    /// Current invalidation generation, read before a cache fill.
    pub fn generation(&self) -> u64 {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.generation
    }

    /// Stores `book` only if nothing invalidated the cache since
    /// `generation` was read. Returns `false` when the result is stale.
    pub fn store(&self, book: RateCardBook, generation: u64) -> bool {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if guard.generation != generation {
            return false;
        }
        guard.entry = Some((Instant::now(), book));
        true
    }

    /// Clears the cached book and bumps the generation so in-flight loads
    /// cannot store an older book.
    pub fn invalidate(&self) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.generation = guard.generation.wrapping_add(1);
        guard.entry = None;
    }
}

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Version status and upload times (tests: `FakeClock`).
    pub clock: SharedClock,
    /// Rate Card versions read by the event handler (invalidated on upload).
    pub book_cache: RateCardBookCache,
    /// Opens stored Meta system user tokens (pricing polls).
    pub cipher: Arc<dyn Cipher>,
    /// Read-only Graph API client (`pricing_analytics`).
    pub graph: GraphClient,
}

fn state(infra: &Infra) -> AppState {
    let db = infra.db.clone();
    AppState {
        rate_cards: Arc::new(DbRateCards::new(db.clone())),
        spend: Arc::new(DbSpendStore::new(db.clone())),
        pricing: Arc::new(DbPricingStore::new(db.clone())),
        workspaces: Arc::new(DirectoryInfo::new(db)),
        clock: infra.clock.clone(),
        verifier: infra.verifier.clone(),
        book_cache: infra.book_cache.clone(),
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

/// Scheduled `pricing_analytics` poll. Used by `main.rs` and Seam-1 tests.
pub fn jobs(infra: &Infra) -> Arc<dyn infra_runtime::ScheduleHandler> {
    Arc::new(Jobs {
        targets: Arc::new(DbPricingTargets::new(
            infra.db.clone(),
            infra.cipher.clone(),
        )),
        graph: Arc::new(GraphPricing::new(infra.graph.clone())),
        store: Arc::new(DbPricingStore::new(infra.db.clone())),
        workspaces: Arc::new(DirectoryInfo::new(infra.db.clone())),
        rate_cards: Arc::new(DbRateCards::new(infra.db.clone())),
        clock: infra.clock.clone(),
    })
}

/// The Lambda app (HTTP + SNS + schedule), as `main.rs` runs it.
pub fn runtime(infra: Infra) -> infra_runtime::App {
    let events = events(&infra);
    let schedule = jobs(&infra);
    infra_runtime::App::new("spend", app(infra))
        .local_port(8086)
        .on_events(events)
        .on_schedule(schedule)
}

/// Stores the repo Rate Card versions not stored yet ("loaded at deploy":
/// `main.rs` runs it at cold start). Idempotent; returns how many it added.
pub async fn seed_rate_cards(infra: &Infra) -> Result<usize, SeedError> {
    let repo = DbRateCards::new(infra.db.clone());
    let added = seed(&repo, BUILTIN_RATE_CARDS, infra.clock.now()).await?;
    if added > 0 {
        infra.book_cache.invalidate();
    }
    Ok(added)
}

/// Every stored Rate Card version, for the pricing engine.
pub async fn load_rate_cards(infra: &Infra) -> Result<RateCardBook, RepoError> {
    load_book(&DbRateCards::new(infra.db.clone())).await
}
