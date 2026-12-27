//! HTTP routes of the `workspace` Lambda. Handlers only translate HTTP <->
//! use case input/output.
//!
//! | route                          | auth   | does                                       |
//! |--------------------------------|--------|--------------------------------------------|
//! | `GET /workspace`               | user   | provision on first call, return profile    |
//! | `PATCH /workspace`             | owner  | timezone, currency, onboarding_completed   |
//! | `PATCH /workspace/me`          | user   | UI language of the caller                  |
//! | `POST /workspace/email-check`  | public | disposable-email check before sign-up      |
//!
//! Every authenticated route provisions first, so call order does not matter.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use shared_entities::User;

use crate::domain::entities::email_policy::{EmailVerdict, check_email};
use crate::domain::entities::profile::Profile;
use crate::domain::repositories::{ProfileRepository, WorkspaceEvents};
use crate::domain::usecases::provision_profile::{ProvisionError, provision_profile};
use crate::domain::usecases::update_settings::{
    SettingsChange, UpdateError, update_language, update_workspace_settings,
};
use crate::presentation::schemas::{
    EmailAllowed, EmailCheck, ErrorBody, MePatch, ProfileResponse, WorkspacePatch,
};

#[derive(Clone)]
pub struct AppState {
    pub profiles: Arc<dyn ProfileRepository>,
    pub events: Arc<dyn WorkspaceEvents>,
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
        .route("/workspace/email-check", post(email_check))
        .with_state(state)
}

fn error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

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

fn body<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
    payload
        .map(|Json(t)| t)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_body"))
}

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

async fn email_check(payload: Result<Json<EmailCheck>, JsonRejection>) -> Response {
    let check = match body(payload) {
        Ok(c) => c,
        Err(res) => return res,
    };
    match check_email(&check.email) {
        EmailVerdict::Allowed => Json(EmailAllowed { allowed: true }).into_response(),
        EmailVerdict::Disposable => error(StatusCode::FORBIDDEN, "disposable_email"),
        EmailVerdict::Malformed => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_email"),
    }
}
