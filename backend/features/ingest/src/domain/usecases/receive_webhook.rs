//! Meta webhook POST: authenticate the raw body with the connection's App
//! Secret (`X-Hub-Signature-256` = `sha256=<hex HMAC-SHA256(body)>`) before
//! anything reads it, then store it once (dedupe by sha256 of the body).

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::domain::entities::raw_payload::{RawPayload, StoreOutcome};
use crate::domain::repositories::{ConnectionRepository, PayloadRepository, RepositoryError};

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
}

pub async fn receive_webhook(
    webhook: ReceivedWebhook,
    connections: &dyn ConnectionRepository,
    payloads: &dyn PayloadRepository,
) -> Result<StoreOutcome, ReceiveError> {
    let connection = connections
        .find(&webhook.connection_id)
        .await?
        .ok_or(ReceiveError::UnknownConnection)?;

    let signature = webhook.signature.as_deref().unwrap_or_default();
    if !signature_is_valid(&connection.app_secret, &webhook.body, signature) {
        return Err(ReceiveError::BadSignature);
    }

    let sha256 = hex::encode(Sha256::digest(&webhook.body));
    let body = String::from_utf8(webhook.body).map_err(|_| ReceiveError::NotUtf8)?;
    Ok(payloads
        .store_once(RawPayload {
            connection_id: connection.connection_id,
            workspace_id: connection.workspace_id,
            sha256,
            body,
            received_at: webhook.received_at,
        })
        .await?)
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
