//! HTTP routes of the `admin` Lambda. Every route takes `AdminUser`: no or
//! bad token -> 401 `unauthorized`, signed in without role `admin` -> 403
//! `forbidden`. The extractor runs before any input is read.
//!
//! | route                        | does                                               |
//! |------------------------------|----------------------------------------------------|
//! | `GET /admin/me`              | the signed-in admin (`id`, `email`)                |
//! | `GET /admin/workspaces`      | `?q=` (ws id or owner email prefix), `limit`, `cursor` |
//! | `GET /admin/workspaces/{id}` | Workspace + Members; 404 `not_found`               |
//! | `GET /admin/users`           | `?q=` (user id or email prefix), `limit`, `cursor` |
//! | `GET /admin/users/{id}`      | user + Workspaces they belong to; 404 `not_found`  |
//!
//! Lists: `{"items": [..], "next_cursor": null | "<opaque>"}`; `limit` 1..=100
//! (default 25). Bad `limit`/`cursor`/unknown param -> 400 `invalid_query`.

use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::{AdminUser, SharedVerifier};

use crate::domain::entities::directory::PageRequest;
use crate::domain::repositories::{DirectoryError, DirectoryRepository};
use crate::domain::usecases::details::{user_detail, workspace_detail};
use crate::domain::usecases::search_users::search_users;
use crate::domain::usecases::search_workspaces::search_workspaces;
use crate::presentation::schemas::{
    ErrorBody, ListQuery, ListResponse, MeResponse, UserDetailJson, UserJson, WorkspaceDetailJson,
    WorkspaceJson,
};

#[derive(Clone)]
pub struct AppState {
    pub directory: Arc<dyn DirectoryRepository>,
    pub verifier: SharedVerifier,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/admin/me", get(me))
        .route("/admin/workspaces", get(list_workspaces))
        .route("/admin/workspaces/{id}", get(get_workspace))
        .route("/admin/users", get(list_users))
        .route("/admin/users/{id}", get(get_user))
        .with_state(state)
}

fn error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

fn directory_error(e: DirectoryError) -> Response {
    match e {
        DirectoryError::InvalidCursor => error(StatusCode::BAD_REQUEST, "invalid_query"),
        DirectoryError::Storage(e) => {
            tracing::error!(error = %e, "directory read failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

/// Validated `q` + paging, or the 400 response.
fn list_input(
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<(String, PageRequest), Response> {
    let bad = || error(StatusCode::BAD_REQUEST, "invalid_query");
    let Query(q) = query.map_err(|_| bad())?;
    let page = PageRequest::new(q.limit, q.cursor).ok_or_else(bad)?;
    Ok((q.q, page))
}

async fn me(AdminUser(user): AdminUser) -> Response {
    Json(MeResponse {
        id: user.id.as_str().to_owned(),
        email: user.email,
    })
    .into_response()
}

async fn list_workspaces(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Response {
    let (q, page) = match list_input(query) {
        Ok(v) => v,
        Err(res) => return res,
    };
    match search_workspaces(state.directory.as_ref(), &q, &page).await {
        Ok(found) => Json(ListResponse::from_page(found, WorkspaceJson::from)).into_response(),
        Err(e) => directory_error(e),
    }
}

async fn get_workspace(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match workspace_detail(state.directory.as_ref(), &id).await {
        Ok(Some(d)) => Json(WorkspaceDetailJson::from(d)).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => directory_error(e),
    }
}

async fn list_users(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Response {
    let (q, page) = match list_input(query) {
        Ok(v) => v,
        Err(res) => return res,
    };
    match search_users(state.directory.as_ref(), &q, &page).await {
        Ok(found) => Json(ListResponse::from_page(found, UserJson::from)).into_response(),
        Err(e) => directory_error(e),
    }
}

async fn get_user(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match user_detail(state.directory.as_ref(), &id).await {
        Ok(Some(d)) => Json(UserDetailJson::from(d)).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => directory_error(e),
    }
}
