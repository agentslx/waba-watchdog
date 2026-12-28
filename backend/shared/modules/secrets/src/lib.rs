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
    /// Recipient Hash key, `"<version>:<base64 >= 32 bytes>"` (`ingest` only;
    /// `docs/runbooks/phone-hash-key.md`).
    pub const PHONE_HASH_KEY: &str = "phone_hash_key";
    /// HMAC key(s) binding a Paddle checkout to its Workspace (`billing` only).
    pub const CHECKOUT_BINDING_KEY: &str = "checkout_binding_key";
    /// Access token signing key, `"<kid>:<base64 PKCS#8 DER Ed25519>"` (`auth` feature only).
    pub const AUTH_SIGNING_KEY: &str = "auth_signing_key";
    /// Access token public keys, `"<kid>:<base64 32 bytes>,..."` (every verifier).
    pub const AUTH_VERIFICATION_KEYS: &str = "auth_verification_keys";
    /// HMAC key for email login codes, base64 of >= 32 random bytes (`auth` feature only).
    pub const AUTH_CODE_KEY: &str = "auth_code_key";
    /// Paddle API key (`pdl_sdbx_apikey_...` / `pdl_live_apikey_...`).
    pub const PADDLE_API_KEY: &str = "paddle_api_key";
    /// Secret of the Paddle notification destination (`pdl_ntfset_...`).
    pub const PADDLE_WEBHOOK_SECRET: &str = "paddle_webhook_secret";
    /// API key of the OpenAI-compatible LLM provider (`templates`: AI Lint).
    pub const LLM_API_KEY: &str = "llm_api_key";
    /// App Secret of the product's own Meta app (`ingest`, Tech Provider;
    /// `docs/runbooks/meta-tech-provider.md`).
    pub const META_APP_SECRET: &str = "meta_app_secret";
    /// Verify token of the product app's webhook (`ingest`, Tech Provider).
    pub const META_WEBHOOK_VERIFY_TOKEN: &str = "meta_webhook_verify_token";
    /// Token of the product Telegram bot (`alerts`, Telegram Channels;
    /// `docs/runbooks/third-party-setup.md` item 19).
    pub const TELEGRAM_BOT_TOKEN: &str = "telegram_bot_token";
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

/// SSM when `SSM_PREFIX` is set (feature `ssm`), else process env. Env
/// secrets are local dev only: with `APP_ENV=prod` or on Lambda
/// ([`infra_env::deployed`]) and no SSM, every read fails with
/// [`Error::Backend`], so the cold start fails instead of reading env.
#[cfg(feature = "env")]
pub async fn from_env() -> Arc<dyn Secrets> {
    #[cfg(feature = "ssm")]
    if let Some(prefix) = std::env::var("SSM_PREFIX")
        .ok()
        .filter(|p| !p.trim().is_empty())
    {
        return Arc::new(ssm::SsmSecrets::from_env(prefix).await);
    }
    if infra_env::deployed() {
        return Arc::new(Refused);
    }
    Arc::new(EnvSecrets::new())
}

/// What [`from_env`] gives when deployed without SSM.
#[cfg(feature = "env")]
struct Refused;

#[cfg(feature = "env")]
#[async_trait]
impl Secrets for Refused {
    async fn get(&self, _name: &str) -> Result<String, Error> {
        Err(Error::Backend(
            "env secrets are refused with APP_ENV=prod and on Lambda: set SSM_PREFIX (feature `ssm`)"
                .to_owned(),
        ))
    }
}
