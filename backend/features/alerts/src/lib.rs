//! `alerts` Lambda (ticket 23): consumes Alert-worthy signals (first:
//! `reclassification.detected` from `templates`), opens Alerts (open ->
//! acknowledged -> resolved, deduped per signal and per fact), picks the
//! Playbook, and delivers through an outbox with retries (email via SES to
//! the Workspace owner, in their language). The Alerts page reads it over
//! HTTP. Ticket 25: Channels (owner email + Slack, Discord, Telegram,
//! email recipients) with routing per Alert type and per-Channel language,
//! managed on `/alerts/channels` (flag `alert_channels`). Ticket 40: Alert
//! Thresholds (registry, admin defaults, Workspace overrides) decide
//! whether a new Alert is sent;
//! the operator edits Playbook texts per locale (versioned, audited).
//!
//! Layers: `presentation` (HTTP, SNS, schedule) -> `domain` (use cases,
//! ports) <- `data` (tables, read model, renderer, notifier).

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
use infra_i18n::Catalog;
use infra_notifier::Notifier;
use infra_runtime::ScheduleHandler;

pub use crate::data::channels_impl::TelegramSetup;
use crate::data::channels_impl::{
    BotTelegramLinks, DbChannels, NotifierWebhookUrls, RandomSecrets, WorkspaceChannels,
};
use crate::data::renderer::CatalogRenderer;
use crate::data::repository_impl::{DbAlerts, DbOutbox, DirectoryWorkspaces};
use crate::data::sender::{HealthDeliveryCounter, NotifierSender, SharedFeatureFlags};
use crate::data::settings_repository::{DbPlaybooks, DbThresholds};
use crate::presentation::event_handlers::{AlertJobs, OnAlertsEvent};
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
    /// Sends to Channels: a `Dispatcher` (email = SES; local: log).
    /// Tests: `RecordingNotifier`.
    pub notifier: Arc<dyn Notifier>,
    /// Backend texts (`Catalog::embedded()`).
    pub catalog: Arc<Catalog>,
    /// App origin for deep links in messages (`APP_URL`).
    pub app_url: String,
    /// Feature flag reader (`alerts`, `alert_channels`).
    pub flags: Arc<infra_flags::Flags>,
    /// Seals Slack / Discord webhook URLs (`cipher_master_keys`).
    pub cipher: Arc<dyn infra_cipher::Cipher>,
    /// The product Telegram bot; `None` = Telegram Channels unavailable.
    pub telegram: Option<TelegramSetup>,
    /// Tests only: accept any http(s) webhook URL (a fake server). Ignored
    /// with `APP_ENV=prod` and on Lambda.
    pub unchecked_webhook_urls: bool,
}

fn state(infra: &Infra) -> AppState {
    let flags: Arc<SharedFeatureFlags> = Arc::new(SharedFeatureFlags::new(infra.flags.clone()));
    let channel_repo = Arc::new(DbChannels::new(infra.db.clone(), infra.cipher.clone()));
    let renderer = Arc::new(CatalogRenderer::new(infra.catalog.clone()));
    AppState {
        alerts: Arc::new(DbAlerts::new(infra.db.clone())),
        outbox: Arc::new(DbOutbox::new(infra.db.clone())),
        channels: Arc::new(WorkspaceChannels::new(
            infra.db.clone(),
            channel_repo.clone(),
            flags.clone(),
        )),
        channel_repo,
        webhook_urls: Arc::new(NotifierWebhookUrls {
            unchecked: infra.unchecked_webhook_urls,
        }),
        secrets: Arc::new(RandomSecrets),
        telegram: Arc::new(BotTelegramLinks::new(
            infra.db.clone(),
            infra.telegram.clone(),
        )),
        texts: renderer.clone(),
        workspaces: Arc::new(DirectoryWorkspaces::new(infra.db.clone())),
        renderer,
        sender: Arc::new(NotifierSender::new(
            infra.notifier.clone(),
            infra.app_url.clone(),
            infra.clock.clone(),
        )),
        health: Arc::new(HealthDeliveryCounter(infra_health::HealthCounters::new(
            infra.db.clone(),
            infra.clock.clone(),
        ))),
        flags,
        thresholds: Arc::new(DbThresholds::new(infra.db.clone())),
        playbooks: Arc::new(DbPlaybooks::new(infra.db.clone())),
        verifier: infra.verifier.clone(),
        clock: infra.clock.clone(),
    }
}

/// Composition root: the HTTP router. Used by `main.rs` and Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    lambda_handler::router(state(&infra))
}

/// SNS handler (signals).
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnAlertsEvent {
        state: state(infra),
    })
}

/// Schedule handler (`deliver-alerts`).
pub fn jobs(infra: &Infra) -> Arc<dyn ScheduleHandler> {
    Arc::new(AlertJobs {
        state: state(infra),
    })
}

/// The Lambda app (HTTP + SNS + schedule), as `main.rs` runs it.
pub fn runtime(infra: Infra) -> infra_runtime::App {
    let events = events(&infra);
    let jobs = jobs(&infra);
    infra_runtime::App::new("alerts", app(infra))
        .local_port(8088)
        .on_events(events)
        .on_schedule(jobs)
}
