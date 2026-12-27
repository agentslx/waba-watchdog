//! Operator tools of the `admin` Lambda. Every route takes `AdminUser`
//! (401 `unauthorized`, 403 `forbidden`, before any input is read).
//!
//! | route                     | does                                                   |
//! |---------------------------|--------------------------------------------------------|
//! | `GET /admin/flags`        | every catalog flag: default, scope, effective value, global/per-Workspace overrides |
//! | `PUT /admin/flags/{name}` | `{workspace_id?, enabled: bool\|null, reason}`; audited |
//! | `GET /admin/audit`        | `?workspace_id=&limit=&cursor=`, newest first           |
//! | `GET /admin/health`       | `?days=1..31` (default 7): counters per UTC day + AWS free tier placeholder |
//!
//! Errors: 400 `invalid_flag` (bad name/scope/body, Workspace value for a
//! global-only flag), 400 `unknown_flag` (not in the catalog), 400
//! `invalid_query`, 400 `reason_required` / `reason_too_long` (> 500 chars).
//! Overrides of Plans/Entitlements are `billing` routes
//! (`/billing/admin/...`): billing owns Entitlements.

use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use infra_auth::{AdminUser, SharedVerifier};
use infra_clock::SharedClock;
use shared_entities::flags::FlagDef;

use crate::domain::entities::directory::PageRequest;
use crate::domain::entities::ops::{DEFAULT_HEALTH_DAYS, MAX_HEALTH_DAYS, Operator};
use crate::domain::repositories::{AuditRepository, FlagRepository, HealthRepository, OpsError};
use crate::domain::usecases::flags::{SetFlag, list_flags, set_flag};
use crate::domain::usecases::health::system_health;
use crate::presentation::ops_schemas::{
    AuditJson, AuditQueryParams, FlagInput, FlagJson, FlagsResponse, HealthQuery, HealthResponse,
};
use crate::presentation::schemas::ListResponse;

#[derive(Clone)]
pub struct OpsState {
    pub flags: Arc<dyn FlagRepository>,
    /// Known flags (`shared_entities::flag_catalog::CATALOG` in production).
    pub catalog: &'static [FlagDef],
    pub audit: Arc<dyn AuditRepository>,
    pub health: Arc<dyn HealthRepository>,
    pub clock: SharedClock,
    pub verifier: SharedVerifier,
}

impl FromRef<OpsState> for SharedVerifier {
    fn from_ref(state: &OpsState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: OpsState) -> Router {
    Router::new()
        .route("/admin/flags", get(get_flags))
        .route("/admin/flags/{name}", put(put_flag))
        .route("/admin/audit", get(get_audit))
        .route("/admin/health", get(get_health))
        .with_state(state)
}

use infra_runtime::http::error_response as error;

fn ops_error(e: OpsError) -> Response {
    match e {
        OpsError::InvalidFlag => error(StatusCode::BAD_REQUEST, "invalid_flag"),
        OpsError::UnknownFlag => error(StatusCode::BAD_REQUEST, "unknown_flag"),
        OpsError::ReasonRequired => error(StatusCode::BAD_REQUEST, "reason_required"),
        OpsError::ReasonTooLong => error(StatusCode::BAD_REQUEST, "reason_too_long"),
        OpsError::InvalidCursor => error(StatusCode::BAD_REQUEST, "invalid_query"),
        OpsError::Storage(e) => {
            tracing::error!(error = %e, "admin ops storage failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

async fn get_flags(AdminUser(_): AdminUser, State(state): State<OpsState>) -> Response {
    match list_flags(state.flags.as_ref(), state.catalog).await {
        Ok(views) => Json(FlagsResponse {
            items: views.into_iter().map(FlagJson::from).collect(),
        })
        .into_response(),
        Err(e) => ops_error(e),
    }
}

async fn put_flag(
    AdminUser(user): AdminUser,
    State(state): State<OpsState>,
    Path(name): Path<String>,
    body: Result<Json<FlagInput>, JsonRejection>,
) -> Response {
    let Ok(Json(input)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_flag");
    };
    let operator = Operator {
        id: user.id.as_str().to_owned(),
        email: user.email,
    };
    let result = set_flag(
        state.flags.as_ref(),
        state.catalog,
        SetFlag {
            name: &name,
            workspace_id: input.workspace_id.as_deref(),
            enabled: input.enabled,
            reason: input.reason,
        },
        &operator,
        state.clock.now(),
    )
    .await;
    match result {
        Ok(view) => Json(FlagJson::from(view)).into_response(),
        Err(e) => ops_error(e),
    }
}

async fn get_audit(
    AdminUser(_): AdminUser,
    State(state): State<OpsState>,
    query: Result<Query<AuditQueryParams>, QueryRejection>,
) -> Response {
    let bad = || error(StatusCode::BAD_REQUEST, "invalid_query");
    let Ok(Query(q)) = query else { return bad() };
    let Some(page) = PageRequest::new(q.limit, q.cursor) else {
        return bad();
    };
    let ws = q.workspace_id.as_deref().filter(|w| !w.is_empty());
    match state.audit.list(ws, &page).await {
        Ok(found) => Json(ListResponse::from_page(found, AuditJson::from)).into_response(),
        Err(e) => ops_error(e),
    }
}

async fn get_health(
    AdminUser(_): AdminUser,
    State(state): State<OpsState>,
    query: Result<Query<HealthQuery>, QueryRejection>,
) -> Response {
    let bad = || error(StatusCode::BAD_REQUEST, "invalid_query");
    let Ok(Query(q)) = query else { return bad() };
    let days = q.days.unwrap_or(DEFAULT_HEALTH_DAYS);
    if !(1..=MAX_HEALTH_DAYS).contains(&days) {
        return bad();
    }
    match system_health(state.health.as_ref(), days).await {
        Ok(report) => Json(HealthResponse::from(report)).into_response(),
        Err(e) => ops_error(e),
    }
}
