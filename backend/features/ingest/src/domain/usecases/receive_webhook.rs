//! Meta webhook POST: authenticate the raw body with the connection's App
//! Secret (`X-Hub-Signature-256` = `sha256=<hex HMAC-SHA256(body)>`) before
//! anything reads it, strip message content and replace recipient phone
//! numbers by country + Recipient Hash (`sanitize_webhook`; the number
//! stays in request memory only), then skip it if the same body was already
//! processed (dedupe by sha256 of the original body, so Meta retries still
//! dedupe), else publish its Observations (`record_observations`) and only
//! then store it with its dedupe marker. At-least-once: a crash before the
//! marker means Meta's retry publishes again; consumers dedupe by the
//! stable event id.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::domain::entities::connection::DataMode;
use crate::domain::entities::connection_health::{
    HealthIssue, HealthScope, IssueCode, Signal, waba_ids_in_payload,
};
use crate::domain::entities::raw_payload::{RawPayload, StoreOutcome};
use crate::domain::entities::recipient::PhoneHashKey;
use crate::domain::repositories::{
    ConnectionRepository, CoverageWatermarks, HealthRecorder, ObservationPublisher,
    ObservationRepository, PayloadRepository, RepositoryError,
};
use crate::domain::usecases::manage_connections::note;
use crate::domain::usecases::record_observations::{RecordError, record_observations};
use crate::domain::usecases::sanitize_webhook::{Pseudonymize, sanitize};

pub struct ReceivedWebhook {
    pub connection_id: String,
    /// Value of the `X-Hub-Signature-256` header, if any.
    pub signature: Option<String>,
    /// Raw request body, exactly as received.
    pub body: Vec<u8>,
    /// Unix seconds.
    pub received_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum ReceiveError {
    #[error("unknown connection")]
    UnknownConnection,
    #[error("missing or invalid signature")]
    BadSignature,
    #[error("body is not UTF-8")]
    NotUtf8,
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    /// Not fully published: no dedupe marker was written, so Meta's retry
    /// is processed again.
    #[error(transparent)]
    Processing(#[from] RecordError),
}

/// Ports the use case needs.
pub struct Ports<'a> {
    pub connections: &'a dyn ConnectionRepository,
    pub payloads: &'a dyn PayloadRepository,
    pub observations: &'a dyn ObservationRepository,
    pub publisher: &'a dyn ObservationPublisher,
    /// Keys the Recipient Hash (secret `phone_hash_key`).
    pub phone_hash_key: &'a PhoneHashKey,
    /// Last event per WABA and webhook errors (connection health).
    pub health: &'a dyn HealthRecorder,
    /// Push marks of the Coverage Watermark (best effort).
    pub coverage: &'a dyn CoverageWatermarks,
}

/// Receives one webhook and records its health signals: the last event of
/// each WABA in the body once it is accepted, or a connection-wide issue
/// when the signature is wrong or processing fails.
pub async fn receive_webhook(
    webhook: ReceivedWebhook,
    ports: Ports<'_>,
) -> Result<StoreOutcome, ReceiveError> {
    let health = ports.health;
    let connection_id = webhook.connection_id.clone();
    let at = webhook.received_at;
    let issue = |code| Signal::Issue(HealthIssue { code, at });
    match process(webhook, ports).await {
        Ok((outcome, waba_ids)) => {
            for waba_id in waba_ids {
                note(
                    health,
                    &connection_id,
                    HealthScope::Waba(waba_id),
                    Signal::Event { at },
                )
                .await;
            }
            Ok(outcome)
        }
        Err(e) => {
            let code = match &e {
                ReceiveError::BadSignature => Some(IssueCode::WebhookSignatureInvalid),
                ReceiveError::Repository(_) | ReceiveError::Processing(_) => {
                    Some(IssueCode::WebhookProcessingFailed)
                }
                ReceiveError::UnknownConnection | ReceiveError::NotUtf8 => None,
            };
            if let Some(code) = code {
                note(health, &connection_id, HealthScope::Connection, issue(code)).await;
            }
            Err(e)
        }
    }
}

async fn process(
    webhook: ReceivedWebhook,
    ports: Ports<'_>,
) -> Result<(StoreOutcome, Vec<String>), ReceiveError> {
    let connection = ports
        .connections
        .find(&webhook.connection_id)
        .await?
        .ok_or(ReceiveError::UnknownConnection)?;

    let signature = webhook.signature.as_deref().unwrap_or_default();
    if !signature_is_valid(&connection.app_secret, &webhook.body, signature) {
        return Err(ReceiveError::BadSignature);
    }

    let sha256 = hex::encode(Sha256::digest(&webhook.body));
    let body = std::str::from_utf8(&webhook.body).map_err(|_| ReceiveError::NotUtf8)?;
    let target = Target {
        connection_id: connection.connection_id,
        workspace_id: connection.workspace_id,
        // Only Webhook-mode connections are served on their own URL.
        source: DataMode::Webhook,
    };
    store(&target, sha256, body, webhook.received_at, &ports).await
}

/// Where an authenticated payload belongs.
pub(crate) struct Target {
    pub connection_id: String,
    pub workspace_id: String,
    /// The push Data Mode it came through (Coverage Watermark source).
    pub source: DataMode,
}

/// Sanitizes, dedupes (by `sha256` of the signed bytes, per connection),
/// publishes the Observations and only then marks the payload processed.
/// Returns the WABA ids of the body (health signals).
pub(crate) async fn store(
    target: &Target,
    sha256: String,
    body: &str,
    received_at: i64,
    ports: &Ports<'_>,
) -> Result<(StoreOutcome, Vec<String>), ReceiveError> {
    let waba_ids = waba_ids_in_payload(body);
    let body = sanitize(
        body,
        &Pseudonymize {
            key: ports.phone_hash_key,
            workspace_id: &target.workspace_id,
        },
    );
    let payload = RawPayload {
        connection_id: target.connection_id.clone(),
        workspace_id: target.workspace_id.clone(),
        sha256,
        body,
        received_at,
    };
    if ports
        .payloads
        .is_processed(&payload.connection_id, &payload.sha256)
        .await?
    {
        return Ok((StoreOutcome::Duplicate, waba_ids));
    }
    // Publish first, mark after: on any failure (or crash) before the mark,
    // Meta gets no 2xx and its retry is processed again.
    let report = record_observations(&payload, ports.observations, ports.publisher).await?;
    ports.payloads.mark_processed(payload).await?;
    // Published and marked: Meta now covers these kinds for the WABAs.
    for (waba_id, kind, event_at) in report.pushed {
        if let Err(e) = ports
            .coverage
            .pushed(&waba_id, kind, target.source, event_at, received_at)
            .await
        {
            tracing::warn!(%waba_id, error = %e, "watermark not advanced");
        }
    }
    Ok((StoreOutcome::Stored, waba_ids))
}

/// Constant-time HMAC check (`Mac::verify_slice`).
pub(crate) fn signature_is_valid(app_secret: &str, body: &[u8], header: &str) -> bool {
    let Some(expected) = header
        .strip_prefix("sha256=")
        .and_then(|h| hex::decode(h).ok())
    else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(app_secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}
