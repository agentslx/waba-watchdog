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

use crate::domain::entities::raw_payload::{RawPayload, StoreOutcome};
use crate::domain::entities::recipient::PhoneHashKey;
use crate::domain::repositories::{
    ConnectionRepository, ObservationPublisher, ObservationRepository, PayloadRepository,
    RepositoryError,
};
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
}

pub async fn receive_webhook(
    webhook: ReceivedWebhook,
    ports: Ports<'_>,
) -> Result<StoreOutcome, ReceiveError> {
    let Ports {
        connections,
        payloads,
        observations,
        publisher,
        phone_hash_key,
    } = ports;
    let connection = connections
        .find(&webhook.connection_id)
        .await?
        .ok_or(ReceiveError::UnknownConnection)?;

    let signature = webhook.signature.as_deref().unwrap_or_default();
    if !signature_is_valid(&connection.app_secret, &webhook.body, signature) {
        return Err(ReceiveError::BadSignature);
    }

    let sha256 = hex::encode(Sha256::digest(&webhook.body));
    let body = std::str::from_utf8(&webhook.body).map_err(|_| ReceiveError::NotUtf8)?;
    let body = sanitize(
        body,
        &Pseudonymize {
            key: phone_hash_key,
            workspace_id: &connection.workspace_id,
        },
    );
    let payload = RawPayload {
        connection_id: connection.connection_id,
        workspace_id: connection.workspace_id,
        sha256,
        body,
        received_at: webhook.received_at,
    };
    if payloads
        .is_processed(&payload.connection_id, &payload.sha256)
        .await?
    {
        return Ok(StoreOutcome::Duplicate);
    }
    // Publish first, mark after: on any failure (or crash) before the mark,
    // Meta gets no 2xx and its retry is processed again.
    record_observations(&payload, observations, publisher).await?;
    payloads.mark_processed(payload).await?;
    Ok(StoreOutcome::Stored)
}

/// Constant-time HMAC check (`Mac::verify_slice`).
fn signature_is_valid(app_secret: &str, body: &[u8], header: &str) -> bool {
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
