//! Rate Card admin routes. Every route takes `AdminUser` (401
//! `unauthorized`, 403 `forbidden` / `mfa_required`, before any input).
//! Product-only (ADR-0008): they live in `spend`, not in the generic
//! `admin` Lambda.
//!
//! | route                                | does                                         |
//! |--------------------------------------|----------------------------------------------|
//! | `GET /spend/admin/rate-cards`        | version history, newest date first + status  |
//! | `POST /spend/admin/rate-cards`       | `{effective_from, csv, reason?}`: new version (201), audited |
//! | `GET /spend/admin/rate-cards/{id}`   | one version with every Market and rate       |
//!
//! Errors: 400 `invalid_body` | `invalid_effective_date` | `reason_too_long`
//! | `{"code":"invalid_rate_card","line":n,"problem":"<csv problem>"}`,
//! 404 `not_found`, 409 `version_exists`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRef, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use infra_auth::{AdminUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_runtime::http::{error_response as error, json_body};

use crate::domain::entities::rate_card::{MAX_CSV_BYTES, Operator};
use crate::domain::repositories::{RateCardRepository, RepoError};
use crate::domain::usecases::rate_cards::{
    UploadError, UploadRateCard, rate_card_detail, rate_card_history, upload_rate_card,
};
use crate::presentation::schemas::{
    CsvErrorJson, UploadBody, VersionDetail, VersionJson, VersionList,
};

#[derive(Clone)]
pub struct AppState {
    pub rate_cards: Arc<dyn RateCardRepository>,
    pub clock: SharedClock,
    pub verifier: SharedVerifier,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/spend/admin/rate-cards", get(list).post(upload))
        .route("/spend/admin/rate-cards/{id}", get(detail))
        // The CSV plus JSON escaping; larger files fail as `invalid_body`.
        .layer(DefaultBodyLimit::max(2 * MAX_CSV_BYTES + 4096))
        .with_state(state)
}

fn repo_error(e: RepoError) -> Response {
    match e {
        RepoError::Exists => error(StatusCode::CONFLICT, "version_exists"),
        RepoError::Storage(e) => {
            tracing::error!(error = %e, "rate card storage failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

async fn list(AdminUser(_): AdminUser, State(state): State<AppState>) -> Response {
    match rate_card_history(state.rate_cards.as_ref(), state.clock.now()).await {
        Ok(history) => Json(VersionList {
            items: history
                .iter()
                .map(|(c, s)| VersionJson::new(c, *s))
                .collect(),
        })
        .into_response(),
        Err(e) => repo_error(e),
    }
}

async fn detail(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match rate_card_detail(state.rate_cards.as_ref(), &id, state.clock.now()).await {
        Ok(Some((c, s))) => Json(VersionDetail::new(&c, s)).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => repo_error(e),
    }
}

async fn upload(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    body: Result<Json<UploadBody>, JsonRejection>,
) -> Response {
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let input = UploadRateCard {
        effective_from: &body.effective_from,
        csv: &body.csv,
        reason: body.reason,
        operator: Operator {
            id: user.id.as_str().to_owned(),
            email: user.email.clone(),
        },
    };
    match upload_rate_card(state.rate_cards.as_ref(), input, state.clock.now()).await {
        Ok((card, status)) => {
            (StatusCode::CREATED, Json(VersionJson::new(&card, status))).into_response()
        }
        Err(UploadError::EffectiveDate) => error(StatusCode::BAD_REQUEST, "invalid_effective_date"),
        Err(UploadError::ReasonTooLong) => error(StatusCode::BAD_REQUEST, "reason_too_long"),
        Err(UploadError::Csv(e)) => (
            StatusCode::BAD_REQUEST,
            Json(CsvErrorJson {
                code: "invalid_rate_card",
                line: e.line,
                problem: e.problem.as_str(),
            }),
        )
            .into_response(),
        Err(UploadError::Repo(e)) => repo_error(e),
    }
}
