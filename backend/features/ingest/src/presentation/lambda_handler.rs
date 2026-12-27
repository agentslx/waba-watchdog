//! HTTP routes of the `ingest` Lambda. Handlers only translate HTTP <-> use
//! case input/output; logic lives in `domain::usecases`.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use infra_clock::SharedClock;
use infra_health::{HealthCounters, counters};

use crate::domain::entities::raw_payload::StoreOutcome;
use crate::domain::entities::recipient::PhoneHashKey;
use crate::domain::repositories::{
    ConnectionRepository, HealthRecorder, ObservationPublisher, ObservationRepository,
    PayloadRepository,
};
use crate::domain::usecases::receive_webhook::{
    Ports, ReceiveError, ReceivedWebhook, receive_webhook,
};
use crate::domain::usecases::verify_subscription::{
    SubscriptionRequest, VerifyError, verify_subscription,
};
use crate::presentation::schemas::VerifyQuery;

#[derive(Clone)]
pub struct AppState {
    pub connections: Arc<dyn ConnectionRepository>,
    pub payloads: Arc<dyn PayloadRepository>,
    pub observations: Arc<dyn ObservationRepository>,
    pub publisher: Arc<dyn ObservationPublisher>,
    pub phone_hash_key: Arc<PhoneHashKey>,
    pub clock: SharedClock,
    /// `event_error` on the admin system health view.
    pub health: HealthCounters,
    /// Connection health per WABA (last event, webhook errors).
    pub health_signals: Arc<dyn HealthRecorder>,
}

const SIGNATURE_HEADER: &str = "x-hub-signature-256";

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/webhooks/meta/{connection_id}",
            get(verify_webhook).post(receive),
        )
        .with_state(state)
}

async fn verify_webhook(
    State(state): State<AppState>,
    Path(connection_id): Path<String>,
    Query(query): Query<VerifyQuery>,
) -> Response {
    let request = SubscriptionRequest {
        connection_id,
        mode: query.mode,
        verify_token: query.verify_token,
        challenge: query.challenge,
    };
    match verify_subscription(request, state.connections.as_ref()).await {
        Ok(challenge) => challenge.into_response(),
        Err(VerifyError::UnknownConnection) => StatusCode::NOT_FOUND.into_response(),
        Err(VerifyError::Rejected) => {
            tracing::warn!("webhook verification rejected");
            StatusCode::FORBIDDEN.into_response()
        }
        Err(VerifyError::Repository(err)) => {
            tracing::error!(error = %err, "webhook verification failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `Bytes` keeps the body raw: nothing parses it before the signature check.
async fn receive(
    State(state): State<AppState>,
    Path(connection_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let webhook = ReceivedWebhook {
        connection_id,
        signature: headers
            .get(SIGNATURE_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
        body: body.to_vec(),
        received_at: state.clock.now(),
    };
    let ports = Ports {
        connections: state.connections.as_ref(),
        payloads: state.payloads.as_ref(),
        observations: state.observations.as_ref(),
        publisher: state.publisher.as_ref(),
        phone_hash_key: &state.phone_hash_key,
        health: state.health_signals.as_ref(),
    };
    match receive_webhook(webhook, ports).await {
        Ok(StoreOutcome::Stored) => StatusCode::OK.into_response(),
        Ok(StoreOutcome::Duplicate) => {
            tracing::info!("duplicate webhook payload ignored");
            StatusCode::OK.into_response()
        }
        Err(ReceiveError::UnknownConnection) => StatusCode::NOT_FOUND.into_response(),
        Err(ReceiveError::BadSignature) => {
            tracing::warn!("webhook signature rejected");
            StatusCode::UNAUTHORIZED.into_response()
        }
        Err(ReceiveError::NotUtf8) => StatusCode::BAD_REQUEST.into_response(),
        Err(ReceiveError::Repository(err)) => {
            // 5xx makes Meta retry later.
            tracing::error!(error = %err, "webhook not stored");
            state.health.incr(counters::EVENT_ERROR, 1).await;
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        Err(ReceiveError::Processing(err)) => {
            // Not all Observations published, nothing marked: Meta retries.
            tracing::error!(error = %err, "webhook observations not published");
            state.health.incr(counters::EVENT_ERROR, 1).await;
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
