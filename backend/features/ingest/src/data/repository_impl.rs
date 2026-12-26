use async_trait::async_trait;

use crate::domain::repositories::VerifyTokenRepository;

/// One verify token from config. Replaced by per-connection hashed tokens
/// in ticket 03.
pub struct ConfiguredVerifyTokenRepository {
    token: String,
}

impl ConfiguredVerifyTokenRepository {
    pub fn new(token: String) -> Self {
        Self { token }
    }
}

#[async_trait]
impl VerifyTokenRepository for ConfiguredVerifyTokenRepository {
    async fn is_valid(&self, token: &str) -> bool {
        !self.token.is_empty() && token == self.token
    }
}
