//! HTTP routes of the `templates` Lambda for signed-in users (`AuthUser`).
//!
//! | route                  | does                                                          |
//! |------------------------|---------------------------------------------------------------|
//! | `GET /templates/lint`  | Lint languages + this month's usage of the monthly Lint Entitlement |
//! | `POST /templates/lint` | `{language, draft: {header?, body, footer?, buttons?}, samples?}` -> findings, verdict, usage |
//!
//! Errors: 400 `invalid_body`; 404 `workspace_not_found` (call `GET
//! /workspace` first); 422 `lint_language_unsupported`, `lint_draft_invalid`;
//! 403 `lint_not_in_plan`, 429 `lint_limit_reached` (body also has
//! `usage`). A refused or invalid Lint is not counted. Lint only reads the
//! draft it gets: it never touches Templates on Meta.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body};

use crate::domain::entities::lint::LintLanguage;
use crate::domain::repositories::{
    EntitlementsRepository, LintRuleRepository, LintUsageRepository, StoreError, WorkspaceLookup,
};
use crate::domain::usecases::lint_template::{LintDeps, LintError, lint_template, lint_usage};
use crate::presentation::schemas::{
    LintInfoResponse, LintRequest, LintResponse, RefusedJson, UsageJson,
};

#[derive(Clone)]
pub struct AppState {
    pub rules: Arc<dyn LintRuleRepository>,
    pub usage: Arc<dyn LintUsageRepository>,
    pub entitlements: Arc<dyn EntitlementsRepository>,
    pub workspaces: Arc<dyn WorkspaceLookup>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

impl AppState {
    fn deps(&self) -> LintDeps<'_> {
        LintDeps {
            rules: self.rules.as_ref(),
            usage: self.usage.as_ref(),
            entitlements: self.entitlements.as_ref(),
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/templates/lint", get(get_lint).post(post_lint))
        .with_state(state)
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "templates storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

async fn workspace_of(state: &AppState, user_id: &str) -> Result<String, Response> {
    match state.workspaces.workspace_of(user_id).await {
        Ok(Some(ws)) => Ok(ws),
        Ok(None) => Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => Err(internal(e)),
    }
}

async fn get_lint(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match workspace_of(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    match lint_usage(&state.deps(), &ws, state.clock.now()).await {
        Ok(usage) => Json(LintInfoResponse {
            languages: LintLanguage::ALL.iter().map(|l| l.as_str()).collect(),
            usage: UsageJson::from(&usage),
        })
        .into_response(),
        Err(e) => internal(e),
    }
}

async fn post_lint(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    body: Result<Json<LintRequest>, JsonRejection>,
) -> Response {
    let request = match json_body(body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let Some(language) = LintLanguage::parse(&request.language) else {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "lint_language_unsupported",
        );
    };
    let ws = match workspace_of(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let draft = request.into_draft();
    let refused = |status: StatusCode, code: &'static str, usage| {
        (
            status,
            Json(RefusedJson {
                code,
                usage: UsageJson::from(&usage),
            }),
        )
            .into_response()
    };
    match lint_template(&state.deps(), &ws, language, &draft, state.clock.now()).await {
        Ok((report, usage)) => Json(LintResponse::new(report, &usage)).into_response(),
        Err(LintError::InvalidDraft(_)) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "lint_draft_invalid")
        }
        Err(LintError::NotInPlan(usage)) => {
            refused(StatusCode::FORBIDDEN, "lint_not_in_plan", usage)
        }
        Err(LintError::LimitReached(usage)) => {
            refused(StatusCode::TOO_MANY_REQUESTS, "lint_limit_reached", usage)
        }
        Err(LintError::Storage(e)) => internal(StoreError::Storage(e)),
    }
}
