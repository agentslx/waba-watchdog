//! Response helpers shared by every feature's presentation layer, so the
//! user-facing error contract (`{"code": "<snake_case>"}`, `backend/CLAUDE.md`)
//! lives in one place.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
}

/// `status` with body `{"code": code}`.
pub fn error_response(status: StatusCode, code: &str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

/// The parsed JSON body, or 400 `{"code": "invalid_body"}`.
pub fn json_body<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, Response> {
    payload
        .map(|Json(t)| t)
        .map_err(|_| error_response(StatusCode::BAD_REQUEST, "invalid_body"))
}
