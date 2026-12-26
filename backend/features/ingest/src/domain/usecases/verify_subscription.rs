//! Meta webhook subscription handshake: Meta sends `hub.mode=subscribe`, a
//! verify token and a challenge; we echo the challenge only if the token is ours.

use crate::domain::repositories::VerifyTokenRepository;

pub struct SubscriptionRequest {
    pub mode: Option<String>,
    pub verify_token: Option<String>,
    pub challenge: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rejected;

/// Returns the challenge to echo back, or `Rejected`.
pub async fn verify_subscription(
    request: SubscriptionRequest,
    tokens: &dyn VerifyTokenRepository,
) -> Result<String, Rejected> {
    let (Some(mode), Some(token), Some(challenge)) =
        (request.mode, request.verify_token, request.challenge)
    else {
        return Err(Rejected);
    };
    if mode == "subscribe" && tokens.is_valid(&token).await {
        Ok(challenge)
    } else {
        Err(Rejected)
    }
}
