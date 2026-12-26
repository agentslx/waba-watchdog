//! Meta webhook subscription handshake: Meta sends `hub.mode=subscribe`, a
//! verify token and a challenge; we echo the challenge only if the token is
//! the one of this Meta App Connection.

use crate::domain::repositories::{ConnectionRepository, RepositoryError};

pub struct SubscriptionRequest {
    pub connection_id: String,
    pub mode: Option<String>,
    pub verify_token: Option<String>,
    pub challenge: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("unknown connection")]
    UnknownConnection,
    #[error("rejected")]
    Rejected,
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

/// Returns the challenge to echo back.
pub async fn verify_subscription(
    request: SubscriptionRequest,
    connections: &dyn ConnectionRepository,
) -> Result<String, VerifyError> {
    let connection = connections
        .find(&request.connection_id)
        .await?
        .ok_or(VerifyError::UnknownConnection)?;
    let (Some(mode), Some(token), Some(challenge)) =
        (request.mode, request.verify_token, request.challenge)
    else {
        return Err(VerifyError::Rejected);
    };
    if mode == "subscribe" && connection.verify_token_matches(&token) {
        Ok(challenge)
    } else {
        Err(VerifyError::Rejected)
    }
}
