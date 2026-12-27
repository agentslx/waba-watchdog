//! Env config (`Config::from_env`, plain values, no secrets) and
//! `Infra::from_config` (live handles; reads secrets). Tests build `Infra`
//! directly (`Db::memory()`, `FakeClock`, `RecordingNotifier`, fake keys).
//!
//! Env:
//! - `AUTH_ISSUER`, `AUTH_AUDIENCE`: `iss` / `aud` of access tokens (every
//!   verifier is configured with the same values).
//! - Secrets (infra-secrets: env locally, SSM `<SSM_PREFIX>/<name>` in AWS):
//!   `auth_signing_key` (`<kid>:<base64 PKCS#8 Ed25519>`), `auth_code_key`
//!   (base64, >= 32 bytes), `auth_verification_keys` (checks our own access
//!   tokens on the two-factor settings routes), `cipher_master_keys` (seals
//!   TOTP secrets).
//! - `AUTH_ALLOWED_ORIGINS`: comma separated app + admin origins (CSRF origin
//!   check, OIDC `return_to`). Default `http://localhost:3000,http://localhost:5173`.
//! - `AUTH_COOKIE_SAME_SITE`: `Strict` (default; app and API on one site),
//!   `Lax`, or `None` (app and API on different sites, e.g. `*.pages.dev`
//!   and `*.workers.dev` before a custom domain).
//! - `SES_FROM_ADDRESS`: verified SES identity for the code email. Unset:
//!   codes go to the log (local only, refused when `APP_ENV=prod` or on Lambda).
//! - `AUTH_OIDC_PROVIDERS`: comma separated OIDC providers (`google`); unset
//!   or empty = email code only. Per provider `<P>` (upper case name):
//!   `AUTH_OIDC_<P>_CLIENT_ID` (required), `AUTH_OIDC_<P>_ISSUER` (default
//!   `https://accounts.google.com` for `google`), secret
//!   `oidc_<name>_client_secret`.
//! - `AUTH_PUBLIC_URL`: public origin of this API (the edge host), for the
//!   OIDC redirect URI `<AUTH_PUBLIC_URL>/auth/oidc/<name>/callback`.
//!   Required with providers; default `http://localhost:8085`.
//! - `DYNAMODB_ENDPOINT` / `DYNAMODB_TABLE`: see `infra_db::DbConfig`.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use infra_auth::SharedVerifier;
use infra_auth::jwt::{AccessTokenSigner, JwtConfig, JwtVerifier, SigningKey};
use infra_cipher::{Cipher, Keyring};
use infra_clock::SharedClock;
use infra_db::DbConfig;
use infra_notifier::{Notifier, SesEmail};

use crate::Infra;
use crate::data::crypto::RealCrypto;
use crate::data::mailer::DevLogNotifier;
pub use crate::data::oidc::OidcProviderConfig;
use crate::domain::repositories::Crypto;

/// Issuer of the built-in `google` provider.
pub const GOOGLE_ISSUER: &str = "https://accounts.google.com";

/// `issuer` shown in authenticator apps (`otpauth://` URI).
pub const TOTP_ISSUER: &str = "WABA Watchdog";

/// Access token lifetime.
pub const ACCESS_TOKEN_TTL_SECS: i64 = 15 * 60;

/// One OIDC provider from env; its client secret comes from infra-secrets.
pub struct OidcProviderEnv {
    pub name: String,
    pub issuer: String,
    pub client_id: String,
}

pub struct Config {
    pub db: DbConfig,
    pub issuer: String,
    pub audience: String,
    /// `None`: codes are logged (local only).
    pub ses_from_address: Option<String>,
    pub allowed_origins: Vec<String>,
    /// `Strict` | `Lax` | `None`.
    pub cookie_same_site: String,
    pub oidc_providers: Vec<OidcProviderEnv>,
    pub public_url: String,
}

fn is_prod() -> bool {
    matches!(
        std::env::var("APP_ENV").as_deref(),
        Ok("prod" | "production")
    )
}

pub fn parse_same_site(value: &str) -> Result<String, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "strict" => Ok("Strict".to_owned()),
        "lax" => Ok("Lax".to_owned()),
        "none" => Ok("None".to_owned()),
        other => Err(format!(
            "AUTH_COOKIE_SAME_SITE={other} (use Strict, Lax or None)"
        )),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let env = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
        let issuer = env("AUTH_ISSUER")?;
        let audience = env("AUTH_AUDIENCE")?;
        let ses_from_address = std::env::var("SES_FROM_ADDRESS").ok();
        if ses_from_address.is_none() && (is_prod() || infra_runtime::on_lambda()) {
            return Err("SES_FROM_ADDRESS is required in prod and on Lambda".to_owned());
        }
        let allowed_origins = std::env::var("AUTH_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:3000,http://localhost:5173".to_owned())
            .split(',')
            .map(|o| o.trim().trim_end_matches('/').to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        let cookie_same_site = match std::env::var("AUTH_COOKIE_SAME_SITE") {
            Ok(v) => parse_same_site(&v)?,
            Err(_) => "Strict".to_owned(),
        };
        let mut oidc_providers = Vec::new();
        for name in std::env::var("AUTH_OIDC_PROVIDERS")
            .unwrap_or_default()
            .split(',')
            .map(|n| n.trim().to_ascii_lowercase())
            .filter(|n| !n.is_empty())
        {
            if !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            {
                return Err(format!("AUTH_OIDC_PROVIDERS: bad name {name}"));
            }
            let upper = name.to_ascii_uppercase();
            let issuer = match std::env::var(format!("AUTH_OIDC_{upper}_ISSUER")) {
                Ok(i) => i,
                Err(_) if name == "google" => GOOGLE_ISSUER.to_owned(),
                Err(_) => return Err(format!("AUTH_OIDC_{upper}_ISSUER is not set")),
            };
            oidc_providers.push(OidcProviderEnv {
                client_id: env(&format!("AUTH_OIDC_{upper}_CLIENT_ID"))?,
                issuer,
                name,
            });
        }
        let public_url = match std::env::var("AUTH_PUBLIC_URL") {
            Ok(u) => u.trim().trim_end_matches('/').to_owned(),
            Err(_) if oidc_providers.is_empty() || !(is_prod() || infra_runtime::on_lambda()) => {
                "http://localhost:8085".to_owned()
            }
            Err(_) => return Err("AUTH_PUBLIC_URL is required with OIDC providers".to_owned()),
        };
        Ok(Config {
            db: DbConfig::from_env()?,
            issuer,
            audience,
            ses_from_address,
            allowed_origins,
            cookie_same_site,
            oidc_providers,
            public_url,
        })
    }
}

impl Infra {
    pub async fn from_config(config: &Config) -> Result<Self, infra_runtime::Error> {
        let secrets = infra_secrets::from_env().await;
        let signing = secrets.get(infra_secrets::names::AUTH_SIGNING_KEY).await?;
        let code_key = secrets.get(infra_secrets::names::AUTH_CODE_KEY).await?;
        let code_key = STANDARD
            .decode(code_key.trim())
            .map_err(|_| "auth_code_key is not base64".to_owned())?;
        let crypto: Arc<dyn Crypto> = Arc::new(RealCrypto::new(code_key)?);
        let signer = AccessTokenSigner::new(
            SigningKey::parse(&signing)?,
            &config.issuer,
            &config.audience,
            ACCESS_TOKEN_TTL_SECS,
        );
        let cipher_keys = secrets
            .get(infra_secrets::names::CIPHER_MASTER_KEYS)
            .await?;
        let cipher: Arc<dyn Cipher> =
            Arc::new(Keyring::parse(&cipher_keys).map_err(|e| e.to_string())?);
        let clock: SharedClock = Arc::new(infra_clock::SystemClock);
        // Always our own tokens here (never AUTH_MODE=dev): the two-factor
        // settings routes check access tokens signed by this Lambda.
        let verifier: SharedVerifier = Arc::new(JwtVerifier::new(
            JwtConfig::from_env().await?,
            clock.clone(),
        ));
        let notifier: Arc<dyn Notifier> = match &config.ses_from_address {
            Some(from) => Arc::new(SesEmail::from_env(from.clone()).await),
            None => {
                tracing::warn!("no SES_FROM_ADDRESS: login codes are logged (local dev only)");
                Arc::new(DevLogNotifier)
            }
        };
        let http = infra_http::client(infra_http::DEFAULT_TIMEOUT);
        let mut oidc_configs = Vec::new();
        for p in &config.oidc_providers {
            oidc_configs.push(OidcProviderConfig {
                client_secret: secrets
                    .get(&format!("oidc_{}_client_secret", p.name))
                    .await?,
                name: p.name.clone(),
                issuer: p.issuer.clone(),
                client_id: p.client_id.clone(),
            });
        }
        let oidc_providers = crate::data::oidc::providers(oidc_configs, &config.public_url, http)?;
        Ok(Infra {
            db: config.db.connect().await?,
            clock,
            notifier,
            signer,
            verifier,
            cipher,
            crypto,
            allowed_origins: config.allowed_origins.clone(),
            cookie_same_site: config.cookie_same_site.clone(),
            oidc_providers,
        })
    }
}
