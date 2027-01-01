//! User-facing routes for Meta App Connections (Polling mode). Owners only.
//!
//! | route                              | does                                          |
//! |------------------------------------|-----------------------------------------------|
//! | `GET /connections`                 | connections of the caller's Workspace         |
//! | `POST /connections`                | validate token, claim + discover WABAs (201)  |
//! | `PUT /connections/{id}/token`      | rotate the system user token                  |
//! | `DELETE /connections/{id}`         | remove connection, free its WABAs (204)       |
//! | `PUT /connections/{id}/webhook`    | Webhook mode: App ID + App Secret, subscribe  |
//! | `POST .../webhook/subscribe`       | retry `subscribed_apps` for every WABA        |
//! | `POST .../webhook/verify-token`    | new verify token (shown once)                 |
//! | `DELETE /connections/{id}/webhook` | back to Polling mode                          |
//! | `POST /connections/tech-provider`  | Embedded Signup: code + WABA id (201)         |
//! | `POST .../tech-provider/subscribe` | retry `subscribed_apps` (Tech Provider)       |
//!
//! Every connection carries `webhook` (`path`, `app_id`; Webhook mode only)
//! and per WABA `health` (`state`, `last_event_at`, `last_poll_at`,
//! `last_error {code, at}`, `subscription {status, at}`).
//!
//! A connect also publishes the discovered Templates as
//! `observation.template_state` (flag `template_monitoring`; best effort).
//!
//! Feature flag `waba_connections` (`shared_entities::flag_catalog`): when
//! off for the caller's Workspace, every route answers 403
//! `feature_disabled` (checked after auth, before any other work). The
//! `/webhook` routes also need `webhook_mode`, the `tech-provider` routes
//! `tech_provider` (default off). Webhook delivery itself is never gated
//! (turning the flag off must not drop data).
//!
//! Errors: 401 `unauthorized`; 403 `workspace_required` | `forbidden` |
//! `feature_disabled`;
//! 400 `invalid_body`; 422 `token_invalid` | `token_missing_scope` |
//! `waba_id_required` | `waba_not_accessible` | `too_many_wabas`;
//! 409 `waba_already_connected` | `waba_already_in_workspace`;
//! 422 `app_id_invalid` | `app_secret_invalid`; 409 `webhook_not_enabled`;
//! 422 `signup_code_invalid`; 409 `tech_provider_connection` (token and
//! webhook routes on a Tech Provider connection, or the Tech Provider retry
//! on another one); 503 `tech_provider_unavailable` (product app not
//! configured);
//! 404 `connection_not_found`; 503 `meta_rate_limited` (+ `Retry-After`);
//! 502 `meta_unavailable`; 500 `internal`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body};

use shared_entities::flag_catalog::{TECH_PROVIDER, WABA_CONNECTIONS, WEBHOOK_MODE};

use crate::domain::entities::tech_provider::ProductApp;
use crate::domain::repositories::{
    BandCountryReports, ConnectionAdmin, CurrencySuggestions, FeatureFlags, HealthRecorder,
    Memberships, MetaGraph, ObservationPublisher, ObservationRepository,
};
use crate::domain::usecases::manage_connections::{
    ConnectRequest, ConnectionError, Ports, connect_polling, list_connections, remove_connection,
    rotate_token,
};
use crate::domain::usecases::tech_provider::{
    SignupRequest, connect_tech_provider, retry_tech_provider_subscription,
};
use crate::domain::usecases::webhook_mode::{
    WebhookRequest, disable_webhook, enable_webhook, new_verify_token, retry_subscription,
};
use crate::presentation::connection_schemas::{
    ConnectBody, ConnectedOut, ConnectionOnlyOut, ConnectionOut, ConnectionsOut, TechProviderBody,
    TokenBody, WebhookBody, WebhookEnabledOut,
};

#[derive(Clone)]
pub struct ConnectionsState {
    pub memberships: Arc<dyn Memberships>,
    pub connections: Arc<dyn ConnectionAdmin>,
    pub graph: Arc<dyn MetaGraph>,
    pub suggestions: Arc<dyn CurrencySuggestions>,
    pub band_countries: Arc<dyn BandCountryReports>,
    pub observations: Arc<dyn ObservationRepository>,
    pub publisher: Arc<dyn ObservationPublisher>,
    pub flags: Arc<dyn FeatureFlags>,
    pub health: Arc<dyn HealthRecorder>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
    /// The product's Meta app (Tech Provider); `None` = not configured.
    pub product_app: Option<Arc<ProductApp>>,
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
            health: self.health.as_ref(),
            band_countries: self.band_countries.as_ref(),
        }
    }
}

pub fn router(state: ConnectionsState) -> Router {
    Router::new()
        .route("/connections", get(list).post(connect))
        .route("/connections/{id}", delete(remove))
        .route("/connections/{id}/token", put(rotate))
        .route(
            "/connections/{id}/webhook",
            put(webhook_enable).delete(webhook_disable),
        )
        .route(
            "/connections/{id}/webhook/subscribe",
            post(webhook_subscribe),
        )
        .route(
            "/connections/{id}/webhook/verify-token",
            post(webhook_verify_token),
        )
        .route("/connections/tech-provider", post(tech_provider_connect))
        .route(
            "/connections/{id}/tech-provider/subscribe",
            post(tech_provider_subscribe),
        )
        .with_state(state)
}

/// 403 `feature_disabled` while `waba_connections` is off for the caller's
/// Workspace. No Workspace yet: the use case answers `workspace_required`.
async fn gate(state: &ConnectionsState, user_id: &str) -> Result<(), Response> {
    gate_all(state, user_id, &[WABA_CONNECTIONS]).await
}

/// As [`gate`], for the Webhook mode routes (`webhook_mode` too).
async fn gate_webhook(state: &ConnectionsState, user_id: &str) -> Result<(), Response> {
    gate_all(state, user_id, &[WABA_CONNECTIONS, WEBHOOK_MODE]).await
}

/// As [`gate`], for the Tech Provider routes (`tech_provider` too).
async fn gate_tech_provider(state: &ConnectionsState, user_id: &str) -> Result<(), Response> {
    gate_all(state, user_id, &[WABA_CONNECTIONS, TECH_PROVIDER]).await
}

async fn gate_all(state: &ConnectionsState, user_id: &str, flags: &[&str]) -> Result<(), Response> {
    match state.memberships.of_user(user_id).await {
        Ok(Some(m)) => {
            for flag in flags {
                if !state.flags.enabled(flag, &m.workspace_id).await {
                    return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
                }
            }
            Ok(())
        }
        Ok(None) => Ok(()),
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
        E::AppIdInvalid => error(unprocessable, "app_id_invalid"),
        E::AppSecretInvalid => error(unprocessable, "app_secret_invalid"),
        E::WebhookNotEnabled => error(StatusCode::CONFLICT, "webhook_not_enabled"),
        E::SignupCodeInvalid => error(unprocessable, "signup_code_invalid"),
        E::TechProviderConnection => error(StatusCode::CONFLICT, "tech_provider_connection"),
        E::TechProviderUnavailable => {
            error(StatusCode::SERVICE_UNAVAILABLE, "tech_provider_unavailable")
        }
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
    let now = state.clock.now();
    match list_connections(&state.ports(), user.id.as_str()).await {
        Ok(views) => Json(ConnectionsOut {
            connections: views.iter().map(|v| ConnectionOut::new(v, now)).collect(),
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
    let now = state.clock.now();
    match connect_polling(&state.ports(), user.id.as_str(), request, now).await {
        Ok(c) => (StatusCode::CREATED, Json(ConnectedOut::new(&c, now))).into_response(),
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
        Ok(c) => Json(ConnectedOut::new(&c, now)).into_response(),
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
    match remove_connection(&state.ports(), user.id.as_str(), &id, state.clock.now()).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failure(e),
    }
}

async fn webhook_enable(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    payload: Result<Json<WebhookBody>, JsonRejection>,
) -> Response {
    if let Err(res) = gate_webhook(&state, user.id.as_str()).await {
        return res;
    }
    let body = match json_body(payload) {
        Ok(b) => b,
        Err(res) => return res,
    };
    let request = WebhookRequest {
        app_id: body.app_id,
        app_secret: body.app_secret,
    };
    let now = state.clock.now();
    match enable_webhook(&state.ports(), user.id.as_str(), &id, request, now).await {
        Ok(w) => Json(WebhookEnabledOut::new(&w, now)).into_response(),
        Err(e) => failure(e),
    }
}

async fn webhook_subscribe(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    if let Err(res) = gate_webhook(&state, user.id.as_str()).await {
        return res;
    }
    let now = state.clock.now();
    match retry_subscription(&state.ports(), user.id.as_str(), &id, now).await {
        Ok(c) => Json(ConnectionOnlyOut {
            connection: ConnectionOut::new(&c, now),
        })
        .into_response(),
        Err(e) => failure(e),
    }
}

async fn webhook_verify_token(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    if let Err(res) = gate_webhook(&state, user.id.as_str()).await {
        return res;
    }
    let now = state.clock.now();
    match new_verify_token(&state.ports(), user.id.as_str(), &id, now).await {
        Ok(w) => Json(WebhookEnabledOut::new(&w, now)).into_response(),
        Err(e) => failure(e),
    }
}

async fn webhook_disable(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    if let Err(res) = gate_webhook(&state, user.id.as_str()).await {
        return res;
    }
    let now = state.clock.now();
    match disable_webhook(&state.ports(), user.id.as_str(), &id, now).await {
        Ok(c) => Json(ConnectionOnlyOut {
            connection: ConnectionOut::new(&c, now),
        })
        .into_response(),
        Err(e) => failure(e),
    }
}

async fn tech_provider_connect(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    payload: Result<Json<TechProviderBody>, JsonRejection>,
) -> Response {
    if let Err(res) = gate_tech_provider(&state, user.id.as_str()).await {
        return res;
    }
    let body = match json_body(payload) {
        Ok(b) => b,
        Err(res) => return res,
    };
    let request = SignupRequest {
        code: body.code,
        waba_id: body.waba_id,
    };
    let now = state.clock.now();
    let app = state.product_app.as_deref();
    match connect_tech_provider(&state.ports(), app, user.id.as_str(), request, now).await {
        Ok(c) => (
            StatusCode::CREATED,
            Json(ConnectionOnlyOut {
                connection: ConnectionOut::new(&c, now),
            }),
        )
            .into_response(),
        Err(e) => failure(e),
    }
}

async fn tech_provider_subscribe(
    State(state): State<ConnectionsState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    if let Err(res) = gate_tech_provider(&state, user.id.as_str()).await {
        return res;
    }
    let now = state.clock.now();
    let app = state.product_app.as_deref();
    match retry_tech_provider_subscription(&state.ports(), app, user.id.as_str(), &id, now).await {
        Ok(c) => Json(ConnectionOnlyOut {
            connection: ConnectionOut::new(&c, now),
        })
        .into_response(),
        Err(e) => failure(e),
    }
}
