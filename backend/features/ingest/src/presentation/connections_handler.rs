//! User-facing routes for Meta App Connections (Polling mode). Owners only.
//!
//! | route                              | does                                          |
//! |------------------------------------|-----------------------------------------------|
//! | `GET /connections`                 | connections of the caller's Workspace         |
//! | `POST /connections`                | validate token, claim + discover WABAs (201)  |
//! | `PUT /connections/{id}/token`      | rotate the system user token                  |
//! | `DELETE /connections/{id}`         | remove connection, free its WABAs (204)       |
//!
//! A connect also publishes the discovered Templates as
//! `observation.template_state` (flag `template_monitoring`; best effort).
//!
//! Feature flag `waba_connections` (`shared_entities::flag_catalog`): when
//! off for the caller's Workspace, every route answers 403
//! `feature_disabled` (checked after auth, before any other work).
//!
//! Errors: 401 `unauthorized`; 403 `workspace_required` | `forbidden` |
//! `feature_disabled`;
//! 400 `invalid_body`; 422 `token_invalid` | `token_missing_scope` |
//! `waba_id_required` | `waba_not_accessible` | `too_many_wabas`;
//! 409 `waba_already_connected` | `waba_already_in_workspace`;
//! 404 `connection_not_found`; 503 `meta_rate_limited` (+ `Retry-After`);
//! 502 `meta_unavailable`; 500 `internal`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body};

use shared_entities::flag_catalog::WABA_CONNECTIONS;

use crate::domain::repositories::{
    ConnectionAdmin, CurrencySuggestions, FeatureFlags, Memberships, MetaGraph,
    ObservationPublisher, ObservationRepository,
};
use crate::domain::usecases::manage_connections::{
    ConnectRequest, ConnectionError, Ports, connect_polling, list_connections, remove_connection,
    rotate_token,
};
use crate::presentation::connection_schemas::{
    ConnectBody, ConnectedOut, ConnectionOut, ConnectionsOut, TokenBody,
};

#[derive(Clone)]
pub struct ConnectionsState {
    pub memberships: Arc<dyn Memberships>,
    pub connections: Arc<dyn ConnectionAdmin>,
    pub graph: Arc<dyn MetaGraph>,
    pub suggestions: Arc<dyn CurrencySuggestions>,
    pub observations: Arc<dyn ObservationRepository>,
    pub publisher: Arc<dyn ObservationPublisher>,
    pub flags: Arc<dyn FeatureFlags>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
}

impl FromRef<ConnectionsState> for SharedVerifier {
    fn from_ref(state: &ConnectionsState) -> Self {
        state.verifier.clone()
    }
}

impl ConnectionsState {
    fn ports(&self) -> Ports<'_> {
        Ports {
            memberships: self.memberships.as_ref(),
            connections: self.connections.as_ref(),
            graph: self.graph.as_ref(),
            suggestions: self.suggestions.as_ref(),
            observations: self.observations.as_ref(),
            publisher: self.publisher.as_ref(),
            flags: self.flags.as_ref(),
        }
    }
}

pub fn router(state: ConnectionsState) -> Router {
    Router::new()
        .route("/connections", get(list).post(connect))
        .route("/connections/{id}", delete(remove))
        .route("/connections/{id}/token", put(rotate))
        .with_state(state)
}

/// 403 `feature_disabled` while `waba_connections` is off for the caller's
/// Workspace. No Workspace yet: the use case answers `workspace_required`.
async fn gate(state: &ConnectionsState, user_id: &str) -> Result<(), Response> {
    match state.memberships.of_user(user_id).await {
        Ok(Some(m)) if !state.flags.enabled(WABA_CONNECTIONS, &m.workspace_id).await => {
            Err(error(StatusCode::FORBIDDEN, "feature_disabled"))
        }
        Ok(_) => Ok(()),
        Err(e) => Err(failure(ConnectionError::Repository(e))),
    }
}

fn failure(e: ConnectionError) -> Response {
    use ConnectionError as E;
    let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
    match e {
        E::WorkspaceRequired => error(StatusCode::FORBIDDEN, "workspace_required"),
        E::Forbidden => error(StatusCode::FORBIDDEN, "forbidden"),
        E::TokenInvalid => error(unprocessable, "token_invalid"),
        E::TokenMissingScope => error(unprocessable, "token_missing_scope"),
        E::WabaIdRequired => error(unprocessable, "waba_id_required"),
        E::WabaNotAccessible => error(unprocessable, "waba_not_accessible"),
        E::TooManyWabas => error(unprocessable, "too_many_wabas"),
        E::WabaAlreadyConnected => error(StatusCode::CONFLICT, "waba_already_connected"),
        E::WabaAlreadyInWorkspace => error(StatusCode::CONFLICT, "waba_already_in_workspace"),
        E::NotFound => error(StatusCode::NOT_FOUND, "connection_not_found"),
        E::RateLimited { retry_after_secs } => {
            tracing::warn!("Meta Graph API rate limit reached");
            let mut res = error(StatusCode::SERVICE_UNAVAILABLE, "meta_rate_limited");
            if let Some(secs) = retry_after_secs
                && let Ok(v) = HeaderValue::from_str(&secs.to_string())
            {
                res.headers_mut().insert(header::RETRY_AFTER, v);
            }
            res
        }
        E::MetaUnavailable(m) => {
            tracing::warn!(error = %m, "Meta Graph API unavailable");
            error(StatusCode::BAD_GATEWAY, "meta_unavailable")
        }
        E::Repository(e) => {
            tracing::error!(error = %e, "connection storage failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

async fn list(State(state): State<ConnectionsState>, AuthUser(user): AuthUser) -> Response {
    if let Err(res) = gate(&state, user.id.as_str()).await {
        return res;
    }
    match list_connections(&state.ports(), user.id.as_str()).await {
        Ok(views) => Json(ConnectionsOut {
            connections: views.iter().map(ConnectionOut::from).collect(),
        })
        .into_response(),
        Err(e) => failure(e),
    }
}

async fn connect(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    payload: Result<Json<ConnectBody>, JsonRejection>,
) -> Response {
    if let Err(res) = gate(&state, user.id.as_str()).await {
        return res;
    }
    let body = match json_body(payload) {
        Ok(b) => b,
        Err(res) => return res,
    };
    let request = ConnectRequest {
        system_user_token: body.system_user_token,
        waba_id: body.waba_id,
    };
    match connect_polling(&state.ports(), user.id.as_str(), request, state.clock.now()).await {
        Ok(c) => (StatusCode::CREATED, Json(ConnectedOut::from(&c))).into_response(),
        Err(e) => failure(e),
    }
}

async fn rotate(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    payload: Result<Json<TokenBody>, JsonRejection>,
) -> Response {
    if let Err(res) = gate(&state, user.id.as_str()).await {
        return res;
    }
    let body = match json_body(payload) {
        Ok(b) => b,
        Err(res) => return res,
    };
    let now = state.clock.now();
    match rotate_token(
        &state.ports(),
        user.id.as_str(),
        &id,
        &body.system_user_token,
        now,
    )
    .await
    {
        Ok(c) => Json(ConnectedOut::from(&c)).into_response(),
        Err(e) => failure(e),
    }
}

async fn remove(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    if let Err(res) = gate(&state, user.id.as_str()).await {
        return res;
    }
    match remove_connection(&state.ports(), user.id.as_str(), &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failure(e),
    }
}
