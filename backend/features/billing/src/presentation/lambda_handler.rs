//! HTTP routes of the `billing` Lambda. Handlers only translate HTTP <->
//! use case input/output.
//!
//! | route                                      | auth     | does                                         |
//! |--------------------------------------------|----------|----------------------------------------------|
//! | `GET /billing`                             | user     | caller's Plan, trial, Entitlements, usage    |
//! | `GET /billing/internal/workspaces/{id}`    | internal | same for any Workspace (other domains)       |
//!
//! `GET /billing` resolves the caller's Workspace through the `workspace`
//! API and starts the trial on first read if `workspace.created` has not
//! arrived yet. Internal callers send `x-internal-token`.

use std::sync::Arc;

use axum::extract::{FromRef, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use subtle::ConstantTimeEq;

use crate::domain::repositories::{
    DirectoryError, EntitlementsPublisher, PlanStateRepository, StorageError, UsageRepository,
    WorkspaceDirectory,
};
use crate::domain::usecases::current_plan::current_plan;
use crate::domain::usecases::start_trial::{Announce, start_trial};
use crate::presentation::schemas::{ErrorBody, PlanResponse};

/// Header carrying the internal service token.
pub const INTERNAL_TOKEN_HEADER: &str = "x-internal-token";

#[derive(Clone)]
pub struct AppState {
    pub plans: Arc<dyn PlanStateRepository>,
    pub usage: Arc<dyn UsageRepository>,
    pub publisher: Arc<dyn EntitlementsPublisher>,
    pub directory: Arc<dyn WorkspaceDirectory>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
    /// `None`: internal routes are disabled (always 401).
    pub internal_token: Option<Arc<str>>,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/billing", get(get_billing))
        .route(
            "/billing/internal/workspaces/{workspace_id}",
            get(get_internal),
        )
        .with_state(state)
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

fn internal_error(e: StorageError) -> Response {
    tracing::error!(error = %e, "billing storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

/// The caller's token, forwarded to the workspace API. Behind the edge it
/// arrives in `X-Client-Authorization` (SigV4 takes `Authorization`).
fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(infra_auth::CLIENT_AUTHORIZATION)
        .or_else(|| headers.get(header::AUTHORIZATION))?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

async fn summary(
    state: &AppState,
    plan: &crate::domain::entities::plan_state::PlanState,
) -> Response {
    match current_plan(plan, state.usage.as_ref(), state.clock.now()).await {
        Ok(s) => Json(PlanResponse::from(s)).into_response(),
        Err(e) => internal_error(e),
    }
}

async fn get_billing(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    let caller = match state.directory.caller_workspace(token).await {
        Ok(c) => c,
        Err(DirectoryError::Refused { status, code }) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::FORBIDDEN);
            return error(status, &code);
        }
        Err(DirectoryError::Unavailable(e)) => {
            tracing::error!(error = %e, "workspace API unavailable");
            return error(StatusCode::SERVICE_UNAVAILABLE, "billing_unavailable");
        }
    };
    let plan = match state.plans.get(&caller.workspace_id).await {
        Ok(Some(p)) => p,
        Ok(None) => match start_trial(
            &caller.workspace_id,
            caller.created_at,
            state.plans.as_ref(),
            state.publisher.as_ref(),
            Announce::IfCreated,
        )
        .await
        {
            Ok(p) => p,
            Err(e) => return internal_error(e),
        },
        Err(e) => return internal_error(e),
    };
    summary(&state, &plan).await
}

fn internal_caller(state: &AppState, headers: &HeaderMap) -> bool {
    let (Some(expected), Some(given)) = (
        state.internal_token.as_deref(),
        headers
            .get(INTERNAL_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok()),
    ) else {
        return false;
    };
    !expected.is_empty() && bool::from(expected.as_bytes().ct_eq(given.as_bytes()))
}

async fn get_internal(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !internal_caller(&state, &headers) {
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    match state.plans.get(&workspace_id).await {
        Ok(Some(plan)) => summary(&state, &plan).await,
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => internal_error(e),
    }
}
