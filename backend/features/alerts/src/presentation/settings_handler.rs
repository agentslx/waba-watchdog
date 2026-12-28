//! Alert Thresholds of the caller's Workspace (app Workspace settings,
//! `AuthUser`, flag `alerts`).
//!
//! | route                                   | does                                         |
//! |-----------------------------------------|----------------------------------------------|
//! | `GET /alerts/settings`                  | `{thresholds:[{key, rule, kind, options?, min?, max?, unit?, code_default, default, override, value, source}], can_edit}` |
//! | `PUT /alerts/settings/thresholds/{key}` | `{value}` (`null` = use the default) -> `{threshold}`; owner only |
//!
//! Effective value = Workspace override > admin default > code default; new
//! Alerts read it at creation. Errors: 404 `workspace_not_found`,
//! `threshold_not_found`; 403 `feature_disabled`, `forbidden` (not the
//! owner); 422 `threshold_invalid_value`; 400 `invalid_body`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use infra_auth::AuthUser;
use infra_runtime::http::{error_response as error, json_body};
use shared_entities::flag_catalog::ALERTS;

use crate::domain::entities::playbook_content::Operator;
use crate::domain::entities::threshold::ThresholdError;
use crate::domain::usecases::thresholds::{
    SetError, effective_thresholds, set_workspace_threshold,
};
use crate::presentation::lambda_handler::{AppState, internal};
use crate::presentation::settings_schemas::{
    OneWorkspaceThresholdJson, SetThresholdBody, WorkspaceSettingsJson, WorkspaceThresholdJson,
};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/alerts/settings", get(get_settings))
        .route("/alerts/settings/thresholds/{key}", put(put_threshold))
        .with_state(state)
}

/// The caller's Workspace and whether they own it; 403 while `alerts` is off.
async fn member(state: &AppState, user_id: &str) -> Result<(String, bool), Response> {
    let (ws, owner) = match state.workspaces.membership(user_id).await {
        Ok(Some(m)) => m,
        Ok(None) => return Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => return Err(internal(e)),
    };
    if !state.flags.enabled(ALERTS, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok((ws, owner))
}

pub(crate) fn set_error(e: SetError) -> Response {
    match e {
        SetError::Threshold(ThresholdError::NotFound) => {
            error(StatusCode::NOT_FOUND, "threshold_not_found")
        }
        SetError::Threshold(ThresholdError::InvalidValue) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "threshold_invalid_value")
        }
        SetError::ReasonRequired => error(StatusCode::BAD_REQUEST, "reason_required"),
        SetError::ReasonTooLong => error(StatusCode::BAD_REQUEST, "reason_too_long"),
        SetError::Store(e) => internal(e),
    }
}

async fn get_settings(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let (ws, owner) = match member(&state, user.id.as_str()).await {
        Ok(m) => m,
        Err(r) => return r,
    };
    match effective_thresholds(state.thresholds.as_ref(), &ws).await {
        Ok(t) => Json(WorkspaceSettingsJson {
            thresholds: t.items().iter().map(WorkspaceThresholdJson::new).collect(),
            can_edit: owner,
        })
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn put_threshold(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(key): Path<String>,
    body: Result<Json<SetThresholdBody>, JsonRejection>,
) -> Response {
    let (ws, owner) = match member(&state, user.id.as_str()).await {
        Ok(m) => m,
        Err(r) => return r,
    };
    if !owner {
        return error(StatusCode::FORBIDDEN, "forbidden");
    }
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Ok(value) = body.value() else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "threshold_invalid_value");
    };
    let by = Operator {
        id: user.id.as_str().to_owned(),
        email: user.email.clone(),
    };
    let now = state.clock.now();
    if let Err(e) =
        set_workspace_threshold(state.thresholds.as_ref(), &ws, &key, value, &by, now).await
    {
        return set_error(e);
    }
    match effective_thresholds(state.thresholds.as_ref(), &ws).await {
        Ok(t) => match t.get(&key) {
            Some(e) => Json(OneWorkspaceThresholdJson {
                threshold: WorkspaceThresholdJson::new(e),
            })
            .into_response(),
            None => error(StatusCode::NOT_FOUND, "threshold_not_found"),
        },
        Err(e) => internal(e),
    }
}
