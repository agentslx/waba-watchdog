//! HTTP routes of the `alerts` Lambda for signed-in users (`AuthUser`).
//!
//! | route                              | does                                                       |
//! |------------------------------------|------------------------------------------------------------|
//! | `GET /alerts`                      | Alerts of the Workspace, newest first; `?state=open\|acknowledged\|resolved`, `?type=reclassification_impending\|reclassification_applied\|quality_downgrade\|budget_warning\|budget_exceeded`, `?cursor=`, `?locale=` |
//! | `GET /alerts/{id}`                 | one Alert + its Playbook (what, why, steps with deep links) + Deliveries; `?locale=` |
//! | `POST /alerts/{id}/acknowledge`    | open -> acknowledged (by the caller); again = no change      |
//! | `POST /alerts/{id}/resolve`        | open/acknowledged -> resolved (by the caller)                 |
//!
//! Texts are rendered in `locale` (app tag, default `en`). Feature flag
//! `alerts` off -> 403 `feature_disabled` (after auth). Channel routes
//! (`/alerts/channels...`): `channels_handler.rs`. Errors: 404
//! `workspace_not_found`, `alert_not_found`; 409 `alert_resolved`; 400
//! `invalid_query`. Advisory only: nothing here acts on Meta.

use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::error_response as error;
use shared_entities::flag_catalog::ALERTS;

use crate::data::repository_impl::is_invalid_cursor;
use crate::domain::entities::alert::{Actor, Alert, AlertKind, AlertState};
use crate::domain::repositories::{
    AlertFilter, AlertRenderer, AlertRepository, AlertSender, ChannelDirectory, ChannelRepository,
    ChannelTexts, DeliveryHealth, FeatureFlags, OutboxRepository, PlaybookRepository,
    SecretGenerator, TelegramLinks, ThresholdRepository, WebhookUrls, WorkspaceDirectory,
};
use crate::domain::usecases::deliver::DeliverDeps;
use crate::domain::usecases::manage_alert::{ActError, Action, act};
use crate::domain::usecases::playbook::playbook_of;
use crate::domain::usecases::raise_alert::RaiseDeps;
use crate::presentation::schemas::{
    AlertDetailJson, AlertJson, AlertListJson, AlertOneJson, DeliveryJson, ListQuery, LocaleQuery,
    PlaybookJson,
};
use crate::presentation::{admin_handler, settings_handler};

/// Alerts per page.
const PAGE: usize = 50;

#[derive(Clone)]
pub struct AppState {
    pub alerts: Arc<dyn AlertRepository>,
    pub outbox: Arc<dyn OutboxRepository>,
    pub channels: Arc<dyn ChannelDirectory>,
    pub channel_repo: Arc<dyn ChannelRepository>,
    pub webhook_urls: Arc<dyn WebhookUrls>,
    pub telegram: Arc<dyn TelegramLinks>,
    /// Action Webhook signing secrets.
    pub secrets: Arc<dyn SecretGenerator>,
    pub texts: Arc<dyn ChannelTexts>,
    pub workspaces: Arc<dyn WorkspaceDirectory>,
    pub renderer: Arc<dyn AlertRenderer>,
    pub sender: Arc<dyn AlertSender>,
    pub health: Arc<dyn DeliveryHealth>,
    pub flags: Arc<dyn FeatureFlags>,
    /// Alert Threshold values (admin defaults, Workspace overrides).
    pub thresholds: Arc<dyn ThresholdRepository>,
    /// Operator Playbook texts (versions).
    pub playbooks: Arc<dyn PlaybookRepository>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

impl AppState {
    pub fn raise_deps(&self) -> RaiseDeps<'_> {
        RaiseDeps {
            alerts: self.alerts.as_ref(),
            channels: self.channels.as_ref(),
            thresholds: self.thresholds.as_ref(),
            playbooks: self.playbooks.as_ref(),
        }
    }

    pub fn deliver_deps(&self) -> DeliverDeps<'_> {
        DeliverDeps {
            outbox: self.outbox.as_ref(),
            alerts: self.alerts.as_ref(),
            channels: self.channels.as_ref(),
            workspaces: self.workspaces.as_ref(),
            renderer: self.renderer.as_ref(),
            sender: self.sender.as_ref(),
            health: self.health.as_ref(),
            texts: self.texts.as_ref(),
            playbooks: self.playbooks.as_ref(),
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/alerts", get(list))
        .route("/alerts/{id}", get(detail))
        .route("/alerts/{id}/acknowledge", post(acknowledge))
        .route("/alerts/{id}/resolve", post(resolve))
        .merge(crate::presentation::channels_handler::routes())
        .with_state(state.clone())
        .merge(settings_handler::router(state.clone()))
        .merge(admin_handler::router(state))
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "alerts storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

/// The caller's Workspace; 403 `feature_disabled` while `alerts` is off.
pub(crate) async fn alerts_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let ws = match state.workspaces.workspace_of(user_id).await {
        Ok(Some(ws)) => ws,
        Ok(None) => return Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => return Err(internal(e)),
    };
    if !state.flags.enabled(ALERTS, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok(ws)
}

fn valid_id(id: &str) -> bool {
    (10..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn timezone(state: &AppState, ws: &str) -> Result<String, Response> {
    state.workspaces.timezone(ws).await.map_err(internal)
}

async fn summary(
    state: &AppState,
    a: &Alert,
    locale: &str,
    tz: &str,
) -> Result<AlertJson, Response> {
    let playbook = playbook_of(state.playbooks.as_ref(), a)
        .await
        .map_err(internal)?;
    Ok(AlertJson::new(
        a,
        &state.renderer.render(a, &playbook, locale, tz),
    ))
}

async fn list(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match alerts_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let filter = AlertFilter {
        state: match q.state.as_deref() {
            None | Some("") => None,
            Some(s) => match AlertState::parse(s) {
                Some(s) => Some(s),
                None => return error(StatusCode::BAD_REQUEST, "invalid_query"),
            },
        },
        kind: match q.kind.as_deref() {
            None | Some("") => None,
            Some(k) => match AlertKind::parse(k) {
                Some(k) => Some(k),
                None => return error(StatusCode::BAD_REQUEST, "invalid_query"),
            },
        },
    };
    let tz = match timezone(&state, &ws).await {
        Ok(tz) => tz,
        Err(r) => return r,
    };
    let locale = q.locale.unwrap_or_default();
    match state
        .alerts
        .list(
            &ws,
            &filter,
            q.cursor.as_deref().filter(|c| !c.is_empty()),
            PAGE,
        )
        .await
    {
        Ok((items, next)) => {
            let mut alerts = Vec::with_capacity(items.len());
            for a in &items {
                match summary(&state, a, &locale, &tz).await {
                    Ok(j) => alerts.push(j),
                    Err(r) => return r,
                }
            }
            Json(AlertListJson { alerts, next }).into_response()
        }
        Err(e) if is_invalid_cursor(&e) => error(StatusCode::BAD_REQUEST, "invalid_query"),
        Err(e) => internal(e),
    }
}

async fn detail(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    query: Result<Query<LocaleQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match alerts_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "alert_not_found");
    }
    let alert = match state.alerts.get(&ws, &id).await {
        Ok(Some(a)) => a.item,
        Ok(None) => return error(StatusCode::NOT_FOUND, "alert_not_found"),
        Err(e) => return internal(e),
    };
    let tz = match timezone(&state, &ws).await {
        Ok(tz) => tz,
        Err(r) => return r,
    };
    let deliveries = match state.outbox.of_alert(&ws, &id).await {
        Ok(d) => d,
        Err(e) => return internal(e),
    };
    // Channel names (a removed Channel has none).
    let names = match state.channel_repo.list(&ws).await {
        Ok(all) => all
            .into_iter()
            .map(|c| (c.channel.id, c.name))
            .collect::<std::collections::HashMap<_, _>>(),
        Err(e) => return internal(e),
    };
    let locale = q.locale.unwrap_or_default();
    let playbook = match playbook_of(state.playbooks.as_ref(), &alert).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    let rendered = state.renderer.render(&alert, &playbook, &locale, &tz);
    Json(AlertDetailJson {
        alert: AlertJson::new(&alert, &rendered),
        playbook: PlaybookJson::new(&rendered),
        deliveries: deliveries
            .iter()
            .map(|d| DeliveryJson::new(d, names.get(&d.channel_id).filter(|n| !n.is_empty())))
            .collect(),
    })
    .into_response()
}

async fn change(
    state: AppState,
    user: infra_auth::User,
    id: String,
    q: Result<Query<LocaleQuery>, QueryRejection>,
    action: Action,
) -> Response {
    let Ok(Query(q)) = q else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let ws = match alerts_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "alert_not_found");
    }
    let actor = Actor {
        user_id: user.id.as_str().to_owned(),
        email: user.email.clone(),
    };
    let now = state.clock.now();
    match act(state.alerts.as_ref(), &ws, &id, action, &actor, now).await {
        Ok(alert) => {
            let tz = match timezone(&state, &ws).await {
                Ok(tz) => tz,
                Err(r) => return r,
            };
            let locale = q.locale.unwrap_or_default();
            match summary(&state, &alert, &locale, &tz).await {
                Ok(alert) => Json(AlertOneJson { alert }).into_response(),
                Err(r) => r,
            }
        }
        Err(ActError::NotFound) => error(StatusCode::NOT_FOUND, "alert_not_found"),
        Err(ActError::AlreadyResolved) => error(StatusCode::CONFLICT, "alert_resolved"),
        Err(ActError::Store(e)) => internal(e),
    }
}

async fn acknowledge(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    q: Result<Query<LocaleQuery>, QueryRejection>,
) -> Response {
    change(state, user, id, q, Action::Acknowledge).await
}

async fn resolve(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    q: Result<Query<LocaleQuery>, QueryRejection>,
) -> Response {
    change(state, user, id, q, Action::Resolve).await
}
