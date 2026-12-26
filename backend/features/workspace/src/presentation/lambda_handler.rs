//! HTTP routes of the `workspace` Lambda. Handlers only translate HTTP <->
//! use case input/output.
//!
//! | route                          | auth   | does                                       |
//! |--------------------------------|--------|--------------------------------------------|
//! | `GET /workspace`               | user   | provision on first call, return account    |
//! | `PATCH /workspace`             | owner  | timezone, currency, onboarding_completed   |
//! | `PATCH /workspace/me`          | user   | UI language of the caller                  |
//! | `POST /workspace/email-check`  | public | disposable-email check before sign-up      |
//!
//! Every authenticated route provisions first, so call order does not matter.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use shared_entities::User;

use crate::domain::entities::account::Account;
use crate::domain::entities::email_policy::{EmailVerdict, check_email};
use crate::domain::repositories::{AccountRepository, WorkspaceEvents};
use crate::domain::usecases::provision_account::{ProvisionError, provision_account};
use crate::domain::usecases::update_settings::{
    SettingsChange, UpdateError, update_language, update_workspace_settings,
};
use crate::presentation::schemas::{
    AccountResponse, EmailAllowed, EmailCheck, ErrorBody, MePatch, WorkspacePatch,
};

#[derive(Clone)]
pub struct AppState {
    pub accounts: Arc<dyn AccountRepository>,
    pub events: Arc<dyn WorkspaceEvents>,
    pub verifier: SharedVerifier,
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

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn ok(account: &Account, user: &User) -> Response {
    Json(AccountResponse::new(account, user.is_admin())).into_response()
}

async fn provisioned(state: &AppState, user: &User) -> Result<Account, Response> {
    provision_account(user, state.accounts.as_ref(), state.events.as_ref(), now())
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
        Ok(account) => ok(&account, &user),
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
    let account = match provisioned(&state, &user).await {
        Ok(a) => a,
        Err(res) => return res,
    };
    let change = SettingsChange {
        timezone: patch.timezone,
        currency: patch.currency,
        onboarding_completed: patch.onboarding_completed,
    };
    match update_workspace_settings(account, change, state.accounts.as_ref()).await {
        Ok(account) => ok(&account, &user),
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
    let account = match provisioned(&state, &user).await {
        Ok(a) => a,
        Err(res) => return res,
    };
    match update_language(account, &patch.language, state.accounts.as_ref()).await {
        Ok(account) => ok(&account, &user),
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
