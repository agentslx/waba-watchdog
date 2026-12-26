use async_trait::async_trait;

/// Knows which webhook verify tokens are valid.
#[async_trait]
pub trait VerifyTokenRepository: Send + Sync {
    async fn is_valid(&self, token: &str) -> bool;
}
