//! Test impl: a fixed token -> user map. Unknown tokens are invalid.
//!
//! ```
//! use infra_auth::testing::FakeTokenVerifier;
//! use infra_auth::{User, UserId};
//! let verifier = FakeTokenVerifier::new()
//!     .with("token-ann", User::new(UserId::new("3f1e9c2a-5b7d-4e8f-9a01-b2c3d4e5f601"), "ann@example.com", true, vec![]));
//! ```

use std::collections::HashMap;

use async_trait::async_trait;

use crate::{AuthError, TokenVerifier, User};

#[derive(Default, Clone)]
pub struct FakeTokenVerifier {
    users: HashMap<String, User>,
}

impl FakeTokenVerifier {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, token: &str, user: User) -> Self {
        self.users.insert(token.to_owned(), user);
        self
    }
}

#[async_trait]
impl TokenVerifier for FakeTokenVerifier {
    async fn verify(&self, token: &str) -> Result<User, AuthError> {
        self.users
            .get(token)
            .cloned()
            .ok_or_else(|| AuthError::Invalid("unknown test token".to_owned()))
    }
}
