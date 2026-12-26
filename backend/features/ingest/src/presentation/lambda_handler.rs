//! HTTP routes of the `ingest` Lambda. Handlers only translate HTTP <-> use
//! case input/output; logic lives in `domain::usecases`.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::domain::repositories::VerifyTokenRepository;
use crate::domain::usecases::verify_subscription::{SubscriptionRequest, verify_subscription};
use crate::presentation::schemas::VerifyQuery;

#[derive(Clone)]
pub struct AppState {
    pub verify_tokens: Arc<dyn VerifyTokenRepository>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/webhook", get(verify_webhook))
        .with_state(state)
}

async fn verify_webhook(
    State(state): State<AppState>,
    Query(query): Query<VerifyQuery>,
) -> Response {
    let request = SubscriptionRequest {
        mode: query.mode,
        verify_token: query.verify_token,
        challenge: query.challenge,
    };
    match verify_subscription(request, state.verify_tokens.as_ref()).await {
        Ok(challenge) => challenge.into_response(),
        Err(_) => {
            tracing::warn!("webhook verification rejected");
            StatusCode::FORBIDDEN.into_response()
        }
    }
}
