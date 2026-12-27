//! Appeal Pack routes (ticket 37), signed-in users (`AuthUser`):
//!
//! | route | does |
//! |-------|------|
//! | `GET /templates/catalog/{template_id}/appeal-pack?revision=` | the pack of an Applied Reclassification (default: the newest): snapshots before/after, Category history, timeline, Observations, Lint evidence, 60-day deadline + days left, fill-in appeal text, AI text state + the AI draft |
//! | `POST /templates/catalog/{template_id}/appeal-pack/draft` | `{revision}`: starts the AI appeal text (async job) |
//! | `GET /templates/catalog/{template_id}/appeal-pack/draft?revision=` | the AI appeal text: `pending` / `running` / `done` (`text`) / `failed` |
//!
//! Gates, after auth: flag `appeal_pack` off -> 403 `feature_disabled`; Plan
//! without the Appeal Pack (Free) -> 403 `appeal_pack_not_in_plan`. The AI
//! text needs flag `appeal_pack_ai_text` (LLM, default off; off -> state
//! `disabled`, the pack works without it), a model (`unavailable`) and AI
//! uses left in the monthly `llm_lints_per_month` Entitlement (shared with
//! AI Lint: `not_in_plan`, `limit_reached`). A failed draft is not counted.
//! Errors: 404 `workspace_not_found`, `template_not_found`,
//! `reclassification_not_found`; 400 `invalid_query`, `invalid_body`.
//! Advisory only: nothing here files an appeal or touches Meta.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::AuthUser;
use infra_runtime::http::{error_response as error, json_body};
use shared_entities::flag_catalog::{APPEAL_PACK, APPEAL_PACK_AI_TEXT};

use crate::domain::entities::appeal_pack::{AppealPack, appeal_pack_in_plan};
use crate::domain::entities::quota::LintUsage;
use crate::domain::usecases::appeal_draft::{
    DraftStart, LoadError, current_draft, draft_usage, load_pack, start_draft,
};
use crate::domain::usecases::appeal_pack::PackError;
use crate::presentation::appeal_schemas::{
    AiTextJson, DraftRequest, DraftResponse, PackJson, PackQuery, status_str,
};
use crate::presentation::lambda_handler::{AppState, internal, workspace_of};
use crate::presentation::schemas::UsageJson;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/templates/catalog/{template_id}/appeal-pack",
            get(get_pack),
        )
        .route(
            "/templates/catalog/{template_id}/appeal-pack/draft",
            get(get_draft).post(post_draft),
        )
        .with_state(state)
}

/// The caller's Workspace, refused while the flag is off or the Plan has
/// no Appeal Pack.
async fn pack_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let ws = workspace_of(state, user_id).await?;
    if !state.flags.enabled(APPEAL_PACK, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    match state.entitlements.get(&ws).await {
        Ok(e) if appeal_pack_in_plan(e.as_ref()) => Ok(ws),
        Ok(_) => Err(error(StatusCode::FORBIDDEN, "appeal_pack_not_in_plan")),
        Err(e) => Err(internal(e)),
    }
}

fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

async fn pack_of(
    state: &AppState,
    ws: &str,
    template_id: &str,
    revision: Option<u32>,
) -> Result<AppealPack, Response> {
    if !valid_id(template_id) {
        return Err(error(StatusCode::NOT_FOUND, "template_not_found"));
    }
    match load_pack(
        state.pack_deps(),
        ws,
        template_id,
        revision,
        state.clock.now(),
    )
    .await
    {
        Ok(p) => Ok(p),
        Err(LoadError::TemplateNotFound) => Err(error(StatusCode::NOT_FOUND, "template_not_found")),
        Err(LoadError::Pack(PackError::NoReclassification)) => {
            Err(error(StatusCode::NOT_FOUND, "reclassification_not_found"))
        }
        Err(LoadError::Storage(e)) => Err(internal(e)),
    }
}

/// Why no AI text could start now (`None` = it can).
async fn ai_block(state: &AppState, ws: &str, usage: &LintUsage) -> Option<&'static str> {
    if !state.flags.enabled(APPEAL_PACK_AI_TEXT, ws).await {
        Some("disabled")
    } else if state.reviewer.is_none() {
        Some("unavailable")
    } else if usage.limit.is_none() {
        Some("not_in_plan")
    } else if !usage.allows_more() {
        Some("limit_reached")
    } else {
        None
    }
}

async fn get_pack(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(template_id): Path<String>,
    query: Result<Query<PackQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match pack_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let pack = match pack_of(&state, &ws, &template_id, q.revision).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let deps = state.draft_deps();
    let usage = match draft_usage(&deps, &ws, now).await {
        Ok(u) => u,
        Err(e) => return internal(e),
    };
    let draft = match current_draft(
        &deps,
        &ws,
        &template_id,
        pack.reclassification.revision,
        now,
    )
    .await
    {
        Ok(d) => d,
        Err(e) => return internal(e),
    };
    let ai = AiTextJson {
        state: ai_block(&state, &ws, &usage).await.unwrap_or("available"),
        usage: UsageJson::from(&usage),
    };
    Json(PackJson::new(pack, ai, draft, now)).into_response()
}

async fn post_draft(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(template_id): Path<String>,
    body: Result<Json<DraftRequest>, JsonRejection>,
) -> Response {
    let request = match json_body(body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let ws = match pack_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let pack = match pack_of(&state, &ws, &template_id, Some(request.revision)).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let deps = state.draft_deps();
    if !state.flags.enabled(APPEAL_PACK_AI_TEXT, &ws).await {
        return match draft_usage(&deps, &ws, now).await {
            Ok(u) => Json(DraftResponse::new("disabled", None, &u)).into_response(),
            Err(e) => internal(e),
        };
    }
    let id = uuid::Uuid::new_v4().to_string();
    match start_draft(&deps, &ws, &pack, id, now).await {
        Ok(DraftStart::Unavailable(u)) => {
            Json(DraftResponse::new("unavailable", None, &u)).into_response()
        }
        Ok(DraftStart::NotInPlan(u)) => {
            Json(DraftResponse::new("not_in_plan", None, &u)).into_response()
        }
        Ok(DraftStart::LimitReached(u)) => {
            Json(DraftResponse::new("limit_reached", None, &u)).into_response()
        }
        Ok(DraftStart::Started(d, u)) => {
            Json(DraftResponse::new(status_str(d.status), Some(*d), &u)).into_response()
        }
        Err(e) => internal(e),
    }
}

async fn get_draft(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(template_id): Path<String>,
    query: Result<Query<DraftRequest>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match pack_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&template_id) {
        return error(StatusCode::NOT_FOUND, "template_not_found");
    }
    let now = state.clock.now();
    let deps = state.draft_deps();
    let draft = match current_draft(&deps, &ws, &template_id, q.revision, now).await {
        Ok(d) => d,
        Err(e) => return internal(e),
    };
    let usage = match draft_usage(&deps, &ws, now).await {
        Ok(u) => u,
        Err(e) => return internal(e),
    };
    let state_name = draft.as_ref().map_or("none", |d| status_str(d.status));
    Json(DraftResponse::new(state_name, draft, &usage)).into_response()
}
