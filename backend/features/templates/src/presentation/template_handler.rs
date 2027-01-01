//! Template monitoring routes (ticket 22), signed-in users (`AuthUser`):
//!
//! | route                                 | does                                               |
//! |---------------------------------------|----------------------------------------------------|
//! | `GET /templates/catalog`              | Templates of the Workspace, by id; `?flagged=true` only flagged ones; `?cursor=` next page |
//! | `GET /templates/catalog/{template_id}`| one Template (with content) + its history (revisions with snapshots, newest first) + recent volume and cost impact |
//! | `GET /templates/analytics/consents`  | per-WABA template analytics consents of the Workspace |
//! | `POST /templates/analytics/consents` | owner records explicit consent and enables Meta's permanent opt-in for one WABA |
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

use crate::domain::entities::template_state::valid_template_id;
use crate::domain::repositories::AnalyticsGraphError;
use crate::domain::usecases::template_analytics::{
    ConsentError, ConsentPorts, cost_impact_of, give_consent, template_volume,
};
use crate::presentation::lambda_handler::{AppState, internal, workspace_of};
use crate::presentation::schemas::{
    CatalogQuery, ConsentBody, ConsentJson, ConsentListJson, ConsentOneJson, TemplateDetailJson,
    TemplateListJson, TemplateSummaryJson,
};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/templates/catalog", get(list))
        .route("/templates/catalog/{template_id}", get(detail))
        .route(
            "/templates/analytics/consents",
            get(list_consents).post(give_consent_route),
        )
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
    if !valid_template_id(&template_id) {
        return error(StatusCode::NOT_FOUND, "template_not_found");
    }
    let record = match state.states.get(&ws, &template_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return error(StatusCode::NOT_FOUND, "template_not_found"),
        Err(e) => return internal(e),
    };
    let now = state.clock.now();
    let cost_deps = state.cost_deps();
    let volume = match template_volume(&cost_deps, &ws, &template_id, now).await {
        Ok(v) => v,
        Err(e) => return internal(e),
    };
    let (from, to) = match record.flag() {
        Some(crate::domain::entities::template_state::Flag::Impending) => {
            (record.category.clone(), record.correct_category.clone())
        }
        Some(crate::domain::entities::template_state::Flag::Applied) => match &record.applied {
            Some(a) => (a.from.clone(), Some(a.to.clone())),
            None => (None, None),
        },
        None => (None, None),
    };
    let cost_impact = match to.as_deref() {
        Some(to) => {
            // The WABA's Meta currency picks the Rate Card currency when
            // the card has several.
            match cost_impact_of(
                &cost_deps,
                &ws,
                &record.waba_id,
                &template_id,
                from.as_deref(),
                to,
                now,
            )
            .await
            {
                Ok(o) => o.impact(),
                Err(e) => return internal(e),
            }
        }
        None => None,
    };
    match state.states.history(&ws, &template_id).await {
        Ok(history) => Json(TemplateDetailJson::new(
            &record,
            &history,
            volume.as_ref(),
            cost_impact,
        ))
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn list_consents(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match monitoring_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    match state.analytics_consents.list(&ws).await {
        Ok(list) => Json(ConsentListJson {
            consents: list.iter().map(ConsentJson::from).collect(),
        })
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn give_consent_route(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    payload: Result<Json<ConsentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let body = match infra_runtime::http::json_body(payload) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let (ws, can_manage) = match state.workspaces.membership(user.id.as_str()).await {
        Ok(Some(m)) => m,
        Ok(None) => return error(StatusCode::NOT_FOUND, "workspace_not_found"),
        Err(e) => return internal(e),
    };
    if !state.flags.enabled(TEMPLATE_MONITORING, &ws).await {
        return error(StatusCode::FORBIDDEN, "feature_disabled");
    }
    let Some(graph) = state.analytics_graph.as_deref() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "meta_unavailable");
    };
    let ports = ConsentPorts {
        targets: state.analytics_targets.as_ref(),
        graph,
        consents: state.analytics_consents.as_ref(),
    };
    let now = state.clock.now();
    match give_consent(
        &ports,
        &ws,
        can_manage,
        user.id.as_str(),
        &user.email,
        &body.connection_id,
        &body.waba_id,
        now,
    )
    .await
    {
        Ok(consent) => (
            StatusCode::CREATED,
            Json(ConsentOneJson {
                consent: ConsentJson::from(&consent),
            }),
        )
            .into_response(),
        Err(ConsentError::Forbidden) => error(StatusCode::FORBIDDEN, "forbidden"),
        Err(ConsentError::NotFound) => error(StatusCode::NOT_FOUND, "connection_not_found"),
        Err(ConsentError::Graph(e)) => match e {
            AnalyticsGraphError::InvalidToken => {
                error(StatusCode::UNPROCESSABLE_ENTITY, "token_invalid")
            }
            AnalyticsGraphError::NoAccess => {
                error(StatusCode::UNPROCESSABLE_ENTITY, "waba_not_accessible")
            }
            AnalyticsGraphError::RateLimited { .. } => {
                error(StatusCode::SERVICE_UNAVAILABLE, "meta_rate_limited")
            }
            AnalyticsGraphError::Unavailable(_) => {
                error(StatusCode::BAD_GATEWAY, "meta_unavailable")
            }
        },
        Err(ConsentError::Store(e)) => internal(e),
    }
}
