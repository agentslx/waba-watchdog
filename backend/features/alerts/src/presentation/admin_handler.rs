//! Operator routes (admin portal): Alert Threshold defaults and the
//! Playbook editor. Every route takes `AdminUser` (401 `unauthorized`, 403
//! `forbidden` / `mfa_required`, before any input is read). Changes are
//! audited in the same transaction: `alerts.threshold.set` /
//! `alerts.threshold.cleared` (target `threshold.<key>`),
//! `alerts.playbook.saved` (target `playbook.<variant>`).
//!
//! | route                                          | does                                  |
//! |------------------------------------------------|---------------------------------------|
//! | `GET /alerts/admin/thresholds`                 | every registry entry: kind, code default, admin default (who, when, why), value in effect |
//! | `PUT /alerts/admin/thresholds/{key}`           | `{value, reason}`; `value: null` clears -> `{threshold}` |
//! | `GET /alerts/admin/playbooks`                  | `{locales, items:[{variant, alert_type, steps, version, customized_locales, updated_at, updated_by}]}` |
//! | `GET /alerts/admin/playbooks/{variant}`        | built-in texts per locale, current operator texts, history |
//! | `PUT /alerts/admin/playbooks/{variant}`        | `{content, reason, base_version}` -> new version (detail) |
//! | `POST /alerts/admin/playbooks/{variant}/preview` | `{content, locale}` -> a sample Alert rendered with it |
//!
//! Errors: 400 `invalid_body`, `reason_required`, `reason_too_long`; 404
//! `threshold_not_found`, `playbook_not_found`; 409 `playbook_conflict`;
//! 422 `threshold_invalid_value`, `playbook_unknown_locale|step|placeholder`,
//! `playbook_text_too_long`, `playbook_text_invalid`.

use std::collections::BTreeMap;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use infra_auth::AdminUser;
use infra_runtime::http::{error_response as error, json_body};

use crate::domain::entities::playbook::PlaybookVariant;
use crate::domain::entities::playbook_content::{CONTENT_LOCALES, ContentError, Operator};
use crate::domain::usecases::playbook::{HISTORY_LIMIT, SaveError, preview, save_playbook};
use crate::domain::usecases::thresholds::{admin_thresholds, set_admin_threshold};
use crate::presentation::lambda_handler::{AppState, internal};
use crate::presentation::settings_handler::set_error;
use crate::presentation::settings_schemas::{
    AdminThresholdJson, AdminThresholdsJson, OneAdminThresholdJson, PlaybookDetailJson,
    PlaybookListJson, PlaybookSummaryJson, PreviewBody, PreviewJson, SavePlaybookBody,
    SetThresholdBody,
};

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/alerts/admin/thresholds", get(list_thresholds))
        .route("/alerts/admin/thresholds/{key}", put(put_threshold))
        .route("/alerts/admin/playbooks", get(list_playbooks))
        .route(
            "/alerts/admin/playbooks/{variant}",
            get(get_playbook).put(put_playbook),
        )
        .route(
            "/alerts/admin/playbooks/{variant}/preview",
            post(preview_playbook),
        )
        .with_state(state)
}

fn operator(user: &infra_auth::User) -> Operator {
    Operator {
        id: user.id.as_str().to_owned(),
        email: user.email.clone(),
    }
}

fn content_error(e: ContentError) -> Response {
    let code = match e {
        ContentError::UnknownLocale => "playbook_unknown_locale",
        ContentError::UnknownStep => "playbook_unknown_step",
        ContentError::UnknownPlaceholder => "playbook_unknown_placeholder",
        ContentError::TooLong => "playbook_text_too_long",
        ContentError::Invalid => "playbook_text_invalid",
    };
    error(StatusCode::UNPROCESSABLE_ENTITY, code)
}

fn variant(key: &str) -> Result<PlaybookVariant, Response> {
    PlaybookVariant::parse(key).ok_or_else(|| error(StatusCode::NOT_FOUND, "playbook_not_found"))
}

async fn thresholds_view(state: &AppState) -> Result<Vec<AdminThresholdJson>, Response> {
    let (t, rows) = admin_thresholds(state.thresholds.as_ref())
        .await
        .map_err(internal)?;
    Ok(t.items()
        .iter()
        .map(|e| AdminThresholdJson::new(e, &rows))
        .collect())
}

async fn list_thresholds(AdminUser(_): AdminUser, State(state): State<AppState>) -> Response {
    match thresholds_view(&state).await {
        Ok(items) => Json(AdminThresholdsJson { items }).into_response(),
        Err(r) => r,
    }
}

async fn put_threshold(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(key): Path<String>,
    body: Result<Json<SetThresholdBody>, JsonRejection>,
) -> Response {
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Ok(value) = body.value() else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "threshold_invalid_value");
    };
    let set = set_admin_threshold(
        state.thresholds.as_ref(),
        &key,
        value,
        &operator(&user),
        body.reason.as_deref(),
        state.clock.now(),
    )
    .await;
    if let Err(e) = set {
        return set_error(e);
    }
    match thresholds_view(&state).await {
        Ok(items) => match items.into_iter().find(|i| i.def.key == key) {
            Some(threshold) => Json(OneAdminThresholdJson { threshold }).into_response(),
            None => error(StatusCode::NOT_FOUND, "threshold_not_found"),
        },
        Err(r) => r,
    }
}

async fn list_playbooks(AdminUser(_): AdminUser, State(state): State<AppState>) -> Response {
    let mut items = Vec::new();
    for v in PlaybookVariant::ALL {
        match state.playbooks.current(v).await {
            Ok(current) => items.push(PlaybookSummaryJson::new(v, current.as_ref())),
            Err(e) => return internal(e),
        }
    }
    Json(PlaybookListJson {
        locales: CONTENT_LOCALES,
        items,
    })
    .into_response()
}

async fn detail(state: &AppState, v: PlaybookVariant) -> Response {
    let history = match state.playbooks.history(v, HISTORY_LIMIT).await {
        Ok(h) => h,
        Err(e) => return internal(e),
    };
    let built_in: BTreeMap<_, _> = CONTENT_LOCALES
        .iter()
        .map(|l| (*l, state.renderer.built_in(v, l)))
        .collect();
    Json(PlaybookDetailJson::new(v, built_in, &history)).into_response()
}

async fn get_playbook(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Response {
    match variant(&key) {
        Ok(v) => detail(&state, v).await,
        Err(r) => r,
    }
}

async fn put_playbook(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(key): Path<String>,
    body: Result<Json<SavePlaybookBody>, JsonRejection>,
) -> Response {
    let v = match variant(&key) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let saved = save_playbook(
        state.playbooks.as_ref(),
        v,
        body.content,
        body.base_version,
        &operator(&user),
        body.reason.as_deref(),
        state.clock.now(),
    )
    .await;
    match saved {
        Ok(_) => detail(&state, v).await,
        Err(SaveError::Content(e)) => content_error(e),
        Err(SaveError::Reason(e)) => set_error(e),
        Err(SaveError::Conflict) => error(StatusCode::CONFLICT, "playbook_conflict"),
        Err(SaveError::Store(e)) => internal(e),
    }
}

async fn preview_playbook(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(key): Path<String>,
    body: Result<Json<PreviewBody>, JsonRejection>,
) -> Response {
    let v = match variant(&key) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if !CONTENT_LOCALES.contains(&body.locale.as_str()) {
        return content_error(ContentError::UnknownLocale);
    }
    match preview(
        state.renderer.as_ref(),
        v,
        body.content,
        &body.locale,
        state.clock.now(),
    ) {
        Ok(r) => Json(PreviewJson::new(&r)).into_response(),
        Err(e) => content_error(e),
    }
}
