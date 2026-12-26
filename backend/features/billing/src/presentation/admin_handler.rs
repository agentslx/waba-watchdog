//! Admin routes of the `billing` Lambda: Plan/Entitlement overrides.
//! `billing` owns Plans and Entitlements, so it owns overrides too and
//! guards these routes itself with `AdminUser` (401 `unauthorized`, 403
//! `forbidden`, checked before the body is read). The admin portal calls
//! them directly (`VITE_BILLING_API_URL`).
//!
//! | route                                             | does                               |
//! |---------------------------------------------------|------------------------------------|
//! | `GET /billing/admin/workspaces/{id}`              | Plan, Entitlements, overrides      |
//! | `POST /billing/admin/workspaces/{id}/overrides`   | set (`value`) or clear (`null`)    |
//!
//! Body `{"target": "plan"|"limit.<name>"|"feature.<id>", "value": ..,
//! "reason": "..", "expires_at": null|<unix secs>}`. Errors: 400
//! `invalid_override` | `reason_required` | `reason_too_long` |
//! `invalid_expiry`, 404 `not_found` (no Plan yet).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::AdminUser;

use crate::domain::entities::overrides::{Admin, OverrideTarget, OverrideValue};
use crate::domain::entities::plan_state::PlanState;
use crate::domain::usecases::current_plan::current_plan;
use crate::domain::usecases::set_override::{OverrideError, OverrideRequest, set_override};
use crate::presentation::lambda_handler::AppState;
use crate::presentation::schemas::{AdminPlanResponse, ErrorBody, OverrideInput};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/billing/admin/workspaces/{workspace_id}", get(view))
        .route(
            "/billing/admin/workspaces/{workspace_id}/overrides",
            post(write_override),
        )
        .with_state(state)
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "billing admin storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

async fn respond(state: &AppState, plan: &PlanState) -> Response {
    match current_plan(
        plan,
        state.usage.as_ref(),
        state.founding.as_ref(),
        state.clock.now(),
    )
    .await
    {
        Ok(s) => Json(AdminPlanResponse::from(s)).into_response(),
        Err(e) => internal(e),
    }
}

async fn view(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Response {
    match state.plans.get(&workspace_id).await {
        Ok(Some(plan)) => respond(&state, &plan).await,
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => internal(e),
    }
}

fn parse(input: OverrideInput) -> Option<OverrideRequest> {
    let target = OverrideTarget::parse(&input.target)?;
    let value = if input.value.is_null() {
        None
    } else {
        Some(OverrideValue::parse(target, &input.value)?)
    };
    Some(OverrideRequest {
        target,
        value,
        reason: input.reason.unwrap_or_default(),
        expires_at: input.expires_at,
    })
}

async fn write_override(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    body: Result<Json<OverrideInput>, JsonRejection>,
) -> Response {
    let Some(req) = body.ok().and_then(|Json(b)| parse(b)) else {
        return error(StatusCode::BAD_REQUEST, "invalid_override");
    };
    let admin = Admin {
        id: user.id.as_str().to_owned(),
        email: user.email,
    };
    let result = set_override(
        &workspace_id,
        req,
        admin,
        state.clock.now(),
        state.plans.as_ref(),
        state.publisher.as_ref(),
    )
    .await;
    match result {
        Ok(plan) => respond(&state, &plan).await,
        Err(OverrideError::NotFound) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(OverrideError::ReasonRequired) => error(StatusCode::BAD_REQUEST, "reason_required"),
        Err(OverrideError::ReasonTooLong) => error(StatusCode::BAD_REQUEST, "reason_too_long"),
        Err(OverrideError::InvalidExpiry) => error(StatusCode::BAD_REQUEST, "invalid_expiry"),
        Err(OverrideError::Storage(e)) => internal(e),
    }
}
