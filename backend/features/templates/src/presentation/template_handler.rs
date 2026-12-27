//! Template monitoring routes (ticket 22), signed-in users (`AuthUser`):
//!
//! | route                                 | does                                               |
//! |---------------------------------------|----------------------------------------------------|
//! | `GET /templates/catalog`              | Templates of the Workspace, by id; `?flagged=true` only flagged ones; `?cursor=` next page |
//! | `GET /templates/catalog/{template_id}`| one Template (with content) + its history (revisions with snapshots, newest first) |
//!
//! Flag (`flagged`): `impending` (`correct_category` differs from the
//! Category) or `applied` (Meta changed the Category; `appeal_until` = 60
//! days later, Meta's appeal window). Feature flag `template_monitoring`
//! off -> 403 `feature_disabled` (after auth). Errors: 404
//! `workspace_not_found`, `template_not_found`; 400 `invalid_query`.
//! Read only: nothing here touches Templates on Meta.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::AuthUser;
use infra_runtime::http::error_response as error;
use shared_entities::flag_catalog::TEMPLATE_MONITORING;

use crate::presentation::lambda_handler::{AppState, internal, workspace_of};
use crate::presentation::schemas::{
    CatalogQuery, TemplateDetailJson, TemplateListJson, TemplateSummaryJson,
};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/templates/catalog", get(list))
        .route("/templates/catalog/{template_id}", get(detail))
        .with_state(state)
}

async fn monitoring_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let ws = workspace_of(state, user_id).await?;
    if !state.flags.enabled(TEMPLATE_MONITORING, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok(ws)
}

async fn list(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: Result<Query<CatalogQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match monitoring_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    match state
        .states
        .list(&ws, q.flagged.unwrap_or(false), q.cursor)
        .await
    {
        Ok((items, next)) => Json(TemplateListJson {
            templates: items.iter().map(TemplateSummaryJson::from).collect(),
            next,
        })
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn detail(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(template_id): Path<String>,
) -> Response {
    let ws = match monitoring_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let valid =
        (1..=32).contains(&template_id.len()) && template_id.bytes().all(|b| b.is_ascii_digit());
    if !valid {
        return error(StatusCode::NOT_FOUND, "template_not_found");
    }
    let record = match state.states.get(&ws, &template_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return error(StatusCode::NOT_FOUND, "template_not_found"),
        Err(e) => return internal(e),
    };
    match state.states.history(&ws, &template_id).await {
        Ok(history) => Json(TemplateDetailJson::new(&record, &history)).into_response(),
        Err(e) => internal(e),
    }
}
