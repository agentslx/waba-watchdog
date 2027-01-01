//! `templates` Lambda. Lint: rule-based review of Template drafts (ticket
//! 35, rules per language edited by the operator, monthly Lint
//! Entitlement) plus the AI Lint review on top (ticket 36: an LLM through
//! any OpenAI-compatible provider, run as an async job, monthly AI Lint
//! Entitlement). Template monitoring (ticket 22): owner of Template state,
//! revisions (snapshots, Category history) and Reclassification detection,
//! fed by `ingest`'s `observation.template_state`; publishes
//! `reclassification.detected`. Appeal Pack (ticket 37): assembled from that
//! history per Applied Reclassification, with an optional AI-drafted appeal
//! text (async job `appeal_pack.draft_requested`, same model as AI Lint).
//!
//! Layers: `presentation` (HTTP, SNS) -> `domain` (use cases, repository
//! traits) <- `data` (repository impls). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_event_bus::{EventBus, EventHandler};

use crate::data::analytics_impl::DbAnalytics;
use crate::data::appeal_impl::{BusAppealDraftQueue, DbAppealDrafts};
use crate::data::datasources::llm_datasource::{LlmSettings, RigReviewer};
use crate::data::feature_flags::SharedFeatureFlags;
use crate::data::graph_analytics::GraphTemplateAnalytics;
use crate::data::repository_impl::{
    DbAiLintUsage, DbEntitlements, DbLintReviews, DbLintRules, DbLintUsage, DirectoryLookup,
};
use crate::data::review_events::{BusAiLintUsageReporter, BusReviewQueue};
use crate::data::template_state_impl::{BusReclassifications, DbTemplateStates};
use crate::domain::repositories::LlmReviewer;
use crate::presentation::event_handlers::OnTemplatesEvent;
use crate::presentation::lambda_handler::{self, AppState};
use crate::presentation::schedule_handler::AnalyticsJobs;
use crate::presentation::{admin_handler, appeal_handler, template_handler};

/// Live handles the feature runs on. `main.rs` builds it with
/// [`Infra::from_config`]; tests build it directly with in-memory impls.
#[derive(Clone)]
pub struct Infra {
    pub db: Db,
    pub verifier: SharedVerifier,
    /// Lint month, rule edit times, review deadlines (tests: `FakeClock`).
    pub clock: SharedClock,
    /// AI Lint review jobs (`lint.review_requested`, consumed by this
    /// Lambda) and AI Lint usage reports to billing (`lint.ai_usage`).
    pub bus: Arc<dyn EventBus>,
    /// The AI Lint model; `None` = AI Lint unavailable (rules still work).
    pub llm: Option<LlmSettings>,
    /// Outbound HTTP for the model calls (`infra_http::client`, timeout
    /// above `LlmSettings::timeout`).
    pub http: infra_http::Client,
    /// Feature flag reader (`lint_rules`, `ai_lint`; catalog
    /// `shared_entities::flag_catalog::CATALOG`).
    pub flags: Arc<infra_flags::Flags>,
    /// Meta Graph API client (`template_analytics`, ticket 38).
    pub graph: infra_meta_graph::GraphClient,
    /// Opens stored Meta system user tokens for template analytics.
    pub cipher: Arc<dyn infra_cipher::Cipher>,
}

fn state(infra: &Infra) -> AppState {
    let reviewer: Option<Arc<dyn LlmReviewer>> = infra.llm.as_ref().and_then(|settings| {
        match RigReviewer::new(settings, infra.http.clone()) {
            Ok(r) => Some(Arc::new(r) as Arc<dyn LlmReviewer>),
            Err(e) => {
                tracing::error!(error = %e, "AI Lint model unavailable");
                None
            }
        }
    });
    let analytics = Arc::new(DbAnalytics::new(infra.db.clone(), infra.cipher.clone()));
    AppState {
        rules: Arc::new(DbLintRules::new(infra.db.clone())),
        usage: Arc::new(DbLintUsage::new(infra.db.clone())),
        ai_usage: Arc::new(DbAiLintUsage::new(infra.db.clone())),
        reviews: Arc::new(DbLintReviews::new(infra.db.clone())),
        reviewer,
        queue: Arc::new(BusReviewQueue::new(infra.bus.clone(), infra.clock.clone())),
        reporter: Arc::new(BusAiLintUsageReporter::new(
            infra.bus.clone(),
            infra.clock.clone(),
        )),
        entitlements: Arc::new(DbEntitlements::new(infra.db.clone())),
        workspaces: Arc::new(DirectoryLookup::new(infra.db.clone())),
        flags: Arc::new(SharedFeatureFlags::new(infra.flags.clone())),
        states: Arc::new(DbTemplateStates::new(infra.db.clone())),
        reclassifications: Arc::new(BusReclassifications::new(infra.bus.clone())),
        analytics_consents: analytics.clone(),
        analytics_store: analytics.clone(),
        analytics_cost: analytics.clone(),
        analytics_targets: analytics,
        analytics_graph: Some(Arc::new(GraphTemplateAnalytics::new(infra.graph.clone()))),
        drafts: Arc::new(DbAppealDrafts::new(infra.db.clone())),
        draft_queue: Arc::new(BusAppealDraftQueue::new(
            infra.bus.clone(),
            infra.clock.clone(),
        )),
        verifier: infra.verifier.clone(),
        clock: infra.clock.clone(),
    }
}

/// Composition root: wires data impls into the use cases and returns the
/// router. Used by `main.rs` and by Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let state = state(&infra);
    lambda_handler::router(state.clone())
        .merge(template_handler::router(state.clone()))
        .merge(appeal_handler::router(state.clone()))
        .merge(admin_handler::router(state))
}

/// SNS handler: billing's `entitlements.changed` -> the local Entitlements
/// copy; `lint.review_requested` -> the AI Lint review job;
/// `appeal_pack.draft_requested` -> the AI appeal text job;
/// `observation.template_state` -> Template state + Reclassification. Used by
/// `main.rs` and by Seam-1 tests.
pub fn events(infra: &Infra) -> Arc<dyn EventHandler> {
    Arc::new(OnTemplatesEvent {
        state: state(infra),
    })
}

/// Scheduled jobs (`poll-template-analytics`, daily). Used by `main.rs`
/// and by Seam-1 tests.
pub fn jobs(infra: &Infra) -> Arc<dyn infra_runtime::ScheduleHandler> {
    let analytics = Arc::new(DbAnalytics::new(infra.db.clone(), infra.cipher.clone()));
    Arc::new(AnalyticsJobs {
        targets: analytics.clone(),
        graph: Arc::new(GraphTemplateAnalytics::new(infra.graph.clone())),
        consents: analytics.clone(),
        store: analytics,
        flags: Arc::new(SharedFeatureFlags::new(infra.flags.clone())),
        clock: infra.clock.clone(),
    })
}
