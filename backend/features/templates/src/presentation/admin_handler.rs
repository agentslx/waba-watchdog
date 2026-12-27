//! Operator routes: Lint rules per language (admin portal). Every route
//! takes `AdminUser` (401 `unauthorized`, 403 `forbidden` /
//! `mfa_required`, before any input is read). Changes are audited
//! (`lint_rule.set`, `lint_rule.delete`, target `lint_rule.<lang>.<id>`).
//!
//! | route                                              | does                                  |
//! |----------------------------------------------------|---------------------------------------|
//! | `GET /templates/admin/lint-rules?language=`        | every rule of the language (seeds the defaults on first read) |
//! | `PUT /templates/admin/lint-rules/{language}/{id}`  | create or replace; body `{kind, signal, severity, enabled?, terms?, threshold?, rewrite, note?, reason?}` |
//! | `DELETE /templates/admin/lint-rules/{language}/{id}?reason=` | 204                          |
//!
//! Errors: 400 `invalid_body` / `invalid_query`; 422
//! `lint_language_unsupported`, `lint_rule_invalid_id|terms|pattern|rewrite|note|threshold`;
//! 404 `lint_rule_not_found`; 409 `lint_rule_conflict` (changed meanwhile).

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use infra_auth::AdminUser;
use infra_runtime::http::{error_response as error, json_body};

use crate::domain::entities::lint::LintLanguage;
use crate::domain::usecases::manage_rules::{
    Operator, RuleError, delete_rule, list_rules, save_rule,
};
use crate::presentation::lambda_handler::{AppState, internal};
use crate::presentation::schemas::{DeleteQuery, RuleBody, RulesQuery, RulesResponse};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/templates/admin/lint-rules", get(get_rules))
        .route(
            "/templates/admin/lint-rules/{language}/{id}",
            put(put_rule).delete(remove_rule),
        )
        .with_state(state)
}

fn rule_error(e: RuleError) -> Response {
    let unprocessable = |code| error(StatusCode::UNPROCESSABLE_ENTITY, code);
    match e {
        RuleError::InvalidId => unprocessable("lint_rule_invalid_id"),
        RuleError::InvalidTerms => unprocessable("lint_rule_invalid_terms"),
        RuleError::InvalidPattern => unprocessable("lint_rule_invalid_pattern"),
        RuleError::InvalidRewrite => unprocessable("lint_rule_invalid_rewrite"),
        RuleError::InvalidNote => unprocessable("lint_rule_invalid_note"),
        RuleError::InvalidThreshold => unprocessable("lint_rule_invalid_threshold"),
        RuleError::NotFound => error(StatusCode::NOT_FOUND, "lint_rule_not_found"),
        RuleError::Conflict => error(StatusCode::CONFLICT, "lint_rule_conflict"),
        RuleError::Storage => internal("lint rule storage"),
    }
}

fn language(tag: &str) -> Result<LintLanguage, Response> {
    LintLanguage::parse(tag).ok_or_else(|| {
        error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "lint_language_unsupported",
        )
    })
}

fn operator(user: &infra_auth::User) -> Operator {
    Operator {
        id: user.id.as_str().to_owned(),
        email: user.email.clone(),
    }
}

async fn get_rules(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    query: Result<Query<RulesQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let lang = match language(&q.language) {
        Ok(l) => l,
        Err(r) => return r,
    };
    match list_rules(state.rules.as_ref(), lang).await {
        Ok(items) => Json(RulesResponse {
            language: lang,
            items,
        })
        .into_response(),
        Err(e) => rule_error(e),
    }
}

async fn put_rule(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path((tag, id)): Path<(String, String)>,
    body: Result<Json<RuleBody>, JsonRejection>,
) -> Response {
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let lang = match language(&tag) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let (input, reason) = body.split();
    let saved = save_rule(
        state.rules.as_ref(),
        lang,
        &id,
        input,
        &operator(&user),
        reason,
        state.clock.now(),
    )
    .await;
    match saved {
        Ok(rule) => Json(rule).into_response(),
        Err(e) => rule_error(e),
    }
}

async fn remove_rule(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path((tag, id)): Path<(String, String)>,
    query: Result<Query<DeleteQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let lang = match language(&tag) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let removed = delete_rule(
        state.rules.as_ref(),
        lang,
        &id,
        &operator(&user),
        q.reason,
        state.clock.now(),
    )
    .await;
    match removed {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => rule_error(e),
    }
}
