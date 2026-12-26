//! Named secrets (master keys, API keys). Read once at cold start, cached.
//!
//! Impls (cargo features):
//! - `env` (default): process env, name upper-snake-cased with an optional
//!   prefix (`cipher_master_keys` -> `CIPHER_MASTER_KEYS`). Local dev.
//! - `memory` (default): fixed map. Tests.
//! - `ssm`: AWS SSM Parameter Store SecureString at `<prefix>/<name>`,
//!   decrypted, cached in process after the first read.
//!
//! Composition root: [`from_env`] picks SSM when `SSM_PREFIX` is set (and the
//! `ssm` feature is on), else env. Never log secret values.

#[cfg(feature = "env")]
mod env;
#[cfg(feature = "memory")]
mod memory;
#[cfg(feature = "ssm")]
pub mod ssm;

use std::sync::Arc;

use async_trait::async_trait;

#[cfg(feature = "env")]
pub use env::EnvSecrets;
#[cfg(feature = "memory")]
pub use memory::MemorySecrets;

/// Well-known secret names.
pub mod names {
    /// Cipher keyring, `"<version>:<base64 32 bytes>,..."` (see `infra-cipher`).
    pub const CIPHER_MASTER_KEYS: &str = "cipher_master_keys";
    /// Shared token for service-to-service reads (`x-internal-token`).
    pub const INTERNAL_API_TOKEN: &str = "internal_api_token";
    /// Paddle API key (`pdl_sdbx_apikey_...` / `pdl_live_apikey_...`).
    pub const PADDLE_API_KEY: &str = "paddle_api_key";
    /// Secret of the Paddle notification destination (`pdl_ntfset_...`).
    pub const PADDLE_WEBHOOK_SECRET: &str = "paddle_webhook_secret";
}

#[async_trait]
pub trait Secrets: Send + Sync {
    /// The secret's value. Empty values count as missing.
    async fn get(&self, name: &str) -> Result<String, Error>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("secret {0} not found")]
    NotFound(String),
    #[error("secret store error: {0}")]
    Backend(String),
}

/// SSM when `SSM_PREFIX` is set (feature `ssm`), else process env.
#[cfg(feature = "env")]
pub async fn from_env() -> Arc<dyn Secrets> {
    #[cfg(feature = "ssm")]
    if let Ok(prefix) = std::env::var("SSM_PREFIX") {
        return Arc::new(ssm::SsmSecrets::from_env(prefix).await);
    }
    Arc::new(EnvSecrets::new())
}
