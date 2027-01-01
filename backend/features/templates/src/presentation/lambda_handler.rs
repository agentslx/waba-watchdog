//! HTTP routes of the `templates` Lambda for signed-in users (`AuthUser`).
//!
//! | route                  | does                                                          |
//! |------------------------|---------------------------------------------------------------|
//! | `GET /templates/lint`  | Lint languages + this month's usage of the monthly Lint Entitlement |
//! | `POST /templates/lint` | `{language, draft: {header?, body, footer?, buttons?}, samples?, ai?}` -> findings, verdict, usage, `ai` |
//! | `GET /templates/lint/reviews/{id}` | AI Lint review: `pending` / `running` / `done` (merged report) / `failed` + AI usage |
//!
//! AI Lint (`ai: true`): the rules answer at once; the LLM review runs as
//! an async job and the app polls the review. `ai.state` says why there is
//! none (`disabled`: feature flag `ai_lint` off; `unavailable`: no model
//! configured; `not_in_plan`; `limit_reached`), never failing the rule
//! Lint. A disabled AI Lint is never counted.
//!
//! Feature flags (`shared_entities::flag_catalog`), checked after auth and
//! before any Entitlement is counted: `lint_rules` off -> 403
//! `feature_disabled` on every route here; `ai_lint` off -> `ai.state =
//! "disabled"`, `GET` says `ai.available: false`, and queued jobs fail
//! without calling the model (the AI Lint is given back). Counted against the
//! monthly AI Lint Entitlement; a failed review is given back. 404
//! `lint_review_not_found`.
//!
//! Errors: 400 `invalid_body`; 404 `workspace_not_found` (call `GET
//! /workspace` first); 422 `lint_language_unsupported`, `lint_draft_invalid`;
//! 403 `lint_not_in_plan`, 429 `lint_limit_reached` (body also has
//! `usage`). A refused or invalid Lint is not counted. Lint only reads the
//! draft it gets: it never touches Templates on Meta.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body};
use shared_entities::flag_catalog::{AI_LINT, LINT_RULES};

use crate::domain::entities::lint::{LintLanguage, TemplateDraft};
use crate::domain::entities::review::ReviewStatus;
use crate::domain::repositories::{
    AiLintUsageReporter, AnalyticsConsentRepository, AppealDraftQueue, AppealDraftRepository,
    CostImpactData, EntitlementsRepository, FeatureFlags, LintReviewRepository, LintRuleRepository,
    LintUsageRepository, LlmReviewer, ReclassificationPublisher, ReviewQueue, StoreError,
    TemplateAnalyticsGraph, TemplateAnalyticsStore, TemplateAnalyticsTargets,
    TemplateStateRepository, WorkspaceLookup,
};
use crate::domain::usecases::ai_review::{AiDeps, AiStart, ai_review, ai_usage, start_ai_review};
use crate::domain::usecases::appeal_draft::{DraftDeps, PackDeps};
use crate::domain::usecases::lint_template::{LintDeps, LintError, lint_template, lint_usage};
use crate::presentation::schemas::{
    AiInfoJson, AiJson, LintInfoResponse, LintRequest, LintResponse, RefusedJson, ReviewResponse,
    UsageJson,
};

#[derive(Clone)]
pub struct AppState {
    pub rules: Arc<dyn LintRuleRepository>,
    pub usage: Arc<dyn LintUsageRepository>,
    /// AI Lints per Workspace and month.
    pub ai_usage: Arc<dyn LintUsageRepository>,
    pub reviews: Arc<dyn LintReviewRepository>,
    /// `None`: no model configured (AI Lint unavailable).
    pub reviewer: Option<Arc<dyn LlmReviewer>>,
    pub queue: Arc<dyn ReviewQueue>,
    pub reporter: Arc<dyn AiLintUsageReporter>,
    pub entitlements: Arc<dyn EntitlementsRepository>,
    pub workspaces: Arc<dyn WorkspaceLookup>,
    pub flags: Arc<dyn FeatureFlags>,
    /// Template state, history, category state Observations (ticket 22).
    pub states: Arc<dyn TemplateStateRepository>,
    pub reclassifications: Arc<dyn ReclassificationPublisher>,
    /// Per-template analytics (ticket 38): consent, volume, cost impact,
    /// targets and the Graph client. `graph: None` disables the Meta calls
    /// (never in production; tests that do not touch analytics).
    pub analytics_consents: Arc<dyn AnalyticsConsentRepository>,
    pub analytics_store: Arc<dyn TemplateAnalyticsStore>,
    pub analytics_cost: Arc<dyn CostImpactData>,
    pub analytics_targets: Arc<dyn TemplateAnalyticsTargets>,
    pub analytics_graph: Option<Arc<dyn TemplateAnalyticsGraph>>,
    /// AI appeal texts (ticket 37) and their job queue.
    pub drafts: Arc<dyn AppealDraftRepository>,
    pub draft_queue: Arc<dyn AppealDraftQueue>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

impl AppState {
    fn deps(&self) -> LintDeps<'_> {
        LintDeps {
            rules: self.rules.as_ref(),
            usage: self.usage.as_ref(),
            entitlements: self.entitlements.as_ref(),
        }
    }

    pub(crate) fn ai_deps(&self) -> AiDeps<'_> {
        AiDeps {
            rules: self.rules.as_ref(),
            usage: self.ai_usage.as_ref(),
            entitlements: self.entitlements.as_ref(),
            reviews: self.reviews.as_ref(),
            reviewer: self.reviewer.as_deref(),
            queue: self.queue.as_ref(),
            reporter: self.reporter.as_ref(),
        }
    }

    pub(crate) fn pack_deps(&self) -> PackDeps<'_> {
        PackDeps {
            states: self.states.as_ref(),
            rules: self.rules.as_ref(),
        }
    }

    pub(crate) fn draft_deps(&self) -> DraftDeps<'_> {
        DraftDeps {
            pack: self.pack_deps(),
            usage: self.ai_usage.as_ref(),
            entitlements: self.entitlements.as_ref(),
            drafts: self.drafts.as_ref(),
            reviewer: self.reviewer.as_deref(),
            queue: self.draft_queue.as_ref(),
            reporter: self.reporter.as_ref(),
        }
    }

    pub(crate) fn cost_deps(&self) -> crate::domain::usecases::template_analytics::CostPorts<'_> {
        crate::domain::usecases::template_analytics::CostPorts {
            store: self.analytics_store.as_ref(),
            data: self.analytics_cost.as_ref(),
            targets: self.analytics_targets.as_ref(),
            workspaces: self.workspaces.as_ref(),
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/templates/lint", get(get_lint).post(post_lint))
        .route("/templates/lint/reviews/{id}", get(get_review))
        .with_state(state)
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "templates storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

pub(crate) async fn workspace_of(state: &AppState, user_id: &str) -> Result<String, Response> {
    match state.workspaces.workspace_of(user_id).await {
        Ok(Some(ws)) => Ok(ws),
        Ok(None) => Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => Err(internal(e)),
    }
}

/// The caller's Workspace, refused with 403 `feature_disabled` while the
/// `lint_rules` flag is off for it.
async fn lint_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let ws = workspace_of(state, user_id).await?;
    if !state.flags.enabled(LINT_RULES, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok(ws)
}

async fn get_lint(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match lint_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let usage = match lint_usage(&state.deps(), &ws, now).await {
        Ok(u) => u,
        Err(e) => return internal(e),
    };
    let ai = match ai_usage(&state.ai_deps(), &ws, now).await {
        Ok(u) => u,
        Err(e) => return internal(e),
    };
    Json(LintInfoResponse {
        languages: LintLanguage::ALL.iter().map(|l| l.as_str()).collect(),
        usage: UsageJson::from(&usage),
        ai: AiInfoJson {
            available: state.reviewer.is_some() && state.flags.enabled(AI_LINT, &ws).await,
            usage: UsageJson::from(&ai),
        },
    })
    .into_response()
}

async fn post_lint(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    body: Result<Json<LintRequest>, JsonRejection>,
) -> Response {
    let request = match json_body(body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let Some(language) = LintLanguage::parse(&request.language) else {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "lint_language_unsupported",
        );
    };
    let ws = match lint_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let wants_ai = request.ai;
    let draft = request.into_draft();
    let refused = |status: StatusCode, code: &'static str, usage| {
        (
            status,
            Json(RefusedJson {
                code,
                usage: UsageJson::from(&usage),
            }),
        )
            .into_response()
    };
    match lint_template(&state.deps(), &ws, language, &draft, state.clock.now()).await {
        Ok((report, usage)) => match ai_part(&state, &ws, wants_ai, language, &draft).await {
            Ok(ai) => Json(LintResponse::new(report, &usage, ai)).into_response(),
            Err(e) => internal(e),
        },
        Err(LintError::InvalidDraft(_)) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "lint_draft_invalid")
        }
        Err(LintError::NotInPlan(usage)) => {
            refused(StatusCode::FORBIDDEN, "lint_not_in_plan", usage)
        }
        Err(LintError::LimitReached(usage)) => {
            refused(StatusCode::TOO_MANY_REQUESTS, "lint_limit_reached", usage)
        }
        Err(LintError::Storage(e)) => internal(StoreError::Storage(e)),
    }
}

/// Starts the AI Lint review when asked (after the rule Lint passed).
async fn ai_part(
    state: &AppState,
    ws: &str,
    wants_ai: bool,
    language: LintLanguage,
    draft: &TemplateDraft,
) -> Result<AiJson, StoreError> {
    let deps = state.ai_deps();
    let now = state.clock.now();
    let json = |state: &'static str, review_id: Option<String>, usage| AiJson {
        state,
        review_id,
        usage: UsageJson::from(&usage),
    };
    if !wants_ai {
        return Ok(json("off", None, ai_usage(&deps, ws, now).await?));
    }
    if !state.flags.enabled(AI_LINT, ws).await {
        return Ok(json("disabled", None, ai_usage(&deps, ws, now).await?));
    }
    let id = uuid::Uuid::new_v4().to_string();
    Ok(
        match start_ai_review(&deps, ws, id, language, draft, now).await? {
            AiStart::Unavailable(u) => json("unavailable", None, u),
            AiStart::NotInPlan(u) => json("not_in_plan", None, u),
            AiStart::LimitReached(u) => json("limit_reached", None, u),
            AiStart::Started(review, u) => {
                let state = if review.status == ReviewStatus::Failed {
                    "failed"
                } else {
                    "pending"
                };
                json(state, Some(review.id), u)
            }
        },
    )
}

async fn get_review(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    let ws = match lint_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    match ai_review(&state.ai_deps(), &ws, &id, state.clock.now()).await {
        Ok(Some((review, usage))) => Json(ReviewResponse::new(review, &usage)).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "lint_review_not_found"),
        Err(e) => internal(e),
    }
}
