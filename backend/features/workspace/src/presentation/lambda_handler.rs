//! HTTP routes of the `workspace` Lambda. Handlers only translate HTTP <->
//! use case input/output.
//!
//! | route                          | auth   | does                                       |
//! |--------------------------------|--------|--------------------------------------------|
//! | `GET /workspace`               | user   | provision on first call, return profile    |
//! | `PATCH /workspace`             | owner  | timezone, currency, onboarding_completed   |
//! | `PATCH /workspace/me`          | user   | UI language of the caller                  |
//! | `GET /workspace/features`      | user   | `{features: {name: bool}}`: client-visible feature flags, effective for the caller's Workspace (cached 30 s) |
//!
//! Every authenticated route provisions first, so call order does not matter.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use shared_entities::User;

use crate::domain::entities::profile::Profile;
use crate::domain::repositories::{FeatureFlags, ProfileRepository, WorkspaceEvents};
use crate::domain::usecases::provision_profile::{ProvisionError, provision_profile};
use crate::domain::usecases::update_settings::{
    SettingsChange, UpdateError, update_language, update_workspace_settings,
};
use crate::presentation::schemas::{MePatch, ProfileResponse, WorkspacePatch};

#[derive(Clone)]
pub struct AppState {
    pub profiles: Arc<dyn ProfileRepository>,
    pub events: Arc<dyn WorkspaceEvents>,
    pub features: Arc<dyn FeatureFlags>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/workspace", get(get_workspace).patch(patch_workspace))
        .route("/workspace/me", patch(patch_me))
        .route("/workspace/features", get(get_features))
        .with_state(state)
}

use infra_runtime::http::error_response as error;

fn ok(profile: &Profile, user: &User) -> Response {
    Json(ProfileResponse::new(profile, user.is_admin())).into_response()
}

async fn provisioned(state: &AppState, user: &User) -> Result<Profile, Response> {
    provision_profile(
        user,
        state.profiles.as_ref(),
        state.events.as_ref(),
        state.clock.now(),
    )
    .await
    .map_err(|e| match e {
        ProvisionError::DisposableEmail => error(StatusCode::FORBIDDEN, "disposable_email"),
        ProvisionError::EmailNotVerified => error(StatusCode::FORBIDDEN, "email_not_verified"),
        ProvisionError::Storage(e) => {
            tracing::error!(error = %e, "provisioning failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    })
}

fn update_error(e: UpdateError) -> Response {
    match e {
        UpdateError::InvalidTimezone => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_timezone"),
        UpdateError::InvalidCurrency => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_currency"),
        UpdateError::InvalidLanguage => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_language"),
        UpdateError::Forbidden => error(StatusCode::FORBIDDEN, "forbidden"),
        UpdateError::Storage(e) => {
            tracing::error!(error = %e, "settings update failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

use infra_runtime::http::json_body as body;

async fn get_workspace(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match provisioned(&state, &user).await {
        Ok(profile) => ok(&profile, &user),
        Err(res) => res,
    }
}

async fn patch_workspace(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    payload: Result<Json<WorkspacePatch>, JsonRejection>,
) -> Response {
    let patch = match body(payload) {
        Ok(p) => p,
        Err(res) => return res,
    };
    let profile = match provisioned(&state, &user).await {
        Ok(a) => a,
        Err(res) => return res,
    };
    let change = SettingsChange {
        timezone: patch.timezone,
        currency: patch.currency,
        onboarding_completed: patch.onboarding_completed,
    };
    match update_workspace_settings(profile, change, state.profiles.as_ref()).await {
        Ok(profile) => ok(&profile, &user),
        Err(e) => update_error(e),
    }
}

async fn patch_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    payload: Result<Json<MePatch>, JsonRejection>,
) -> Response {
    let patch = match body(payload) {
        Ok(p) => p,
        Err(res) => return res,
    };
    let profile = match provisioned(&state, &user).await {
        Ok(a) => a,
        Err(res) => return res,
    };
    match update_language(profile, &patch.language, state.profiles.as_ref()).await {
        Ok(profile) => ok(&profile, &user),
        Err(e) => update_error(e),
    }
}

/// How long the app (and any cache between) may reuse the features.
const FEATURES_MAX_AGE: &str = "private, max-age=30";

async fn get_features(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let profile = match provisioned(&state, &user).await {
        Ok(p) => p,
        Err(res) => return res,
    };
    let features = state
        .features
        .client_features(&profile.workspace.id)
        .await
        .into_iter()
        .map(|(name, on)| (name.to_owned(), serde_json::Value::Bool(on)))
        .collect::<serde_json::Map<_, _>>();
    (
        [(axum::http::header::CACHE_CONTROL, FEATURES_MAX_AGE)],
        Json(serde_json::json!({ "features": features })),
    )
        .into_response()
}
