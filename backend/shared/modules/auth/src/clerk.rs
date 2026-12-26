//! Clerk session JWT verification ("manual JWT verification" in Clerk docs):
//!
//! 1. Token from `Authorization: Bearer` (the app is cross-origin to the API).
//! 2. Algorithm must be RS256; the key is the JWKS entry with the token's
//!    `kid`, from `<issuer>/.well-known/jwks.json`.
//! 3. Signature, `exp` and `nbf` (5 s clock skew, as Clerk's SDKs), and `iss`
//!    equal to the instance Frontend API URL.
//! 4. `azp`, when present, must be one of the authorized parties (app
//!    origins); this blocks CSRF from other origins.
//! 5. `sts=pending` (session with an unfinished task) is rejected.
//!
//! JWKS is cached for an hour. An unknown `kid` (key rotation) triggers a
//! refetch, at most once per 30 s. If a refetch fails, cached keys keep
//! working.

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;

use crate::claims::UserClaims;
use crate::{AuthError, TokenVerifier, User};

const KEYS_TTL: Duration = Duration::from_secs(3600);
const MIN_REFETCH: Duration = Duration::from_secs(30);
const CLOCK_SKEW_SECS: u64 = 5;
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct ClerkConfig {
    /// Instance Frontend API URL, e.g. `https://clerk.example.com` or
    /// `https://<slug>.clerk.accounts.dev`. Must equal the token `iss`.
    pub issuer: String,
    pub jwks_url: String,
    /// Allowed `azp` values: the app origins (`https://app.example.com`).
    pub authorized_parties: Vec<String>,
}

impl ClerkConfig {
    pub fn new(issuer: &str, authorized_parties: Vec<String>) -> Self {
        let issuer = issuer.trim_end_matches('/').to_owned();
        ClerkConfig {
            jwks_url: format!("{issuer}/.well-known/jwks.json"),
            issuer,
            authorized_parties,
        }
    }

    /// `CLERK_ISSUER`, `CLERK_AUTHORIZED_PARTIES` (comma separated),
    /// optional `CLERK_JWKS_URL`.
    pub fn from_env() -> Result<Self, String> {
        let issuer = std::env::var("CLERK_ISSUER")
            .map_err(|_| "CLERK_ISSUER is not set (or use AUTH_MODE=dev locally)".to_owned())?;
        let parties: Vec<String> = std::env::var("CLERK_AUTHORIZED_PARTIES")
            .unwrap_or_default()
            .split(',')
            .map(|p| p.trim().trim_end_matches('/').to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        if parties.is_empty() {
            return Err("CLERK_AUTHORIZED_PARTIES is not set".to_owned());
        }
        let mut config = ClerkConfig::new(&issuer, parties);
        if let Ok(url) = std::env::var("CLERK_JWKS_URL") {
            config.jwks_url = url;
        }
        Ok(config)
    }
}

#[derive(Default)]
struct KeyCache {
    keys: HashMap<String, DecodingKey>,
    fetched_at: Option<Instant>,
}

pub struct ClerkVerifier {
    config: ClerkConfig,
    client: reqwest::Client,
    cache: RwLock<KeyCache>,
    refetch: tokio::sync::Mutex<()>,
}

#[derive(Deserialize)]
struct SessionClaims {
    #[serde(default)]
    azp: Option<String>,
    #[serde(default)]
    sts: Option<String>,
    #[serde(flatten)]
    user: UserClaims,
}

impl ClerkVerifier {
    pub fn new(config: ClerkConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .expect("reqwest client builds with static config");
        ClerkVerifier {
            config,
            client,
            cache: RwLock::new(KeyCache::default()),
            refetch: tokio::sync::Mutex::new(()),
        }
    }

    /// Cached key for `kid`, plus whether the cache is still fresh.
    fn cached(&self, kid: &str) -> (Option<DecodingKey>, bool) {
        let cache = self.cache.read().expect("key cache lock");
        let fresh = cache.fetched_at.is_some_and(|t| t.elapsed() < KEYS_TTL);
        (cache.keys.get(kid).cloned(), fresh)
    }

    fn fetched_recently(&self) -> bool {
        let cache = self.cache.read().expect("key cache lock");
        cache.fetched_at.is_some_and(|t| t.elapsed() < MIN_REFETCH)
    }

    async fn fetch_keys(&self) -> Result<HashMap<String, DecodingKey>, String> {
        let response = self
            .client
            .get(&self.config.jwks_url)
            .send()
            .await
            .map_err(|e| format!("JWKS request failed: {}", e.without_url()))?;
        if !response.status().is_success() {
            return Err(format!("JWKS returned {}", response.status()));
        }
        let set: JwkSet = response
            .json()
            .await
            .map_err(|_| "JWKS body is not a JWK set".to_owned())?;
        Ok(set
            .keys
            .iter()
            .filter_map(|jwk| {
                let kid = jwk.common.key_id.clone()?;
                DecodingKey::from_jwk(jwk).ok().map(|key| (kid, key))
            })
            .collect())
    }

    async fn key(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        if let (Some(key), true) = self.cached(kid) {
            return Ok(key);
        }
        let _guard = self.refetch.lock().await;
        let (stale, fresh) = self.cached(kid);
        if let (Some(key), true) = (&stale, fresh) {
            return Ok(key.clone());
        }
        if stale.is_none() && self.fetched_recently() {
            return Err(AuthError::Invalid("unknown signing key".to_owned()));
        }
        match self.fetch_keys().await {
            Ok(keys) => {
                let mut cache = self.cache.write().expect("key cache lock");
                cache.keys = keys;
                cache.fetched_at = Some(Instant::now());
                cache
                    .keys
                    .get(kid)
                    .cloned()
                    .ok_or_else(|| AuthError::Invalid("unknown signing key".to_owned()))
            }
            Err(reason) => match stale {
                Some(key) => {
                    tracing::warn!(%reason, "JWKS refetch failed, using cached key");
                    Ok(key)
                }
                None => Err(AuthError::Unavailable(reason)),
            },
        }
    }
}

#[async_trait]
impl TokenVerifier for ClerkVerifier {
    async fn verify(&self, token: &str) -> Result<User, AuthError> {
        let header =
            decode_header(token).map_err(|_| AuthError::Invalid("malformed token".to_owned()))?;
        if header.alg != Algorithm::RS256 {
            return Err(AuthError::Invalid("unexpected algorithm".to_owned()));
        }
        let kid = header
            .kid
            .ok_or_else(|| AuthError::Invalid("token has no kid".to_owned()))?;
        let key = self.key(&kid).await?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.leeway = CLOCK_SKEW_SECS;
        validation.validate_nbf = true;
        validation.validate_aud = false; // Clerk session tokens carry no `aud`.
        validation.set_issuer(&[&self.config.issuer]);
        validation.set_required_spec_claims(&["exp", "nbf", "iss", "sub"]);
        let claims = decode::<SessionClaims>(token, &key, &validation)
            .map_err(|e| AuthError::Invalid(format!("{:?}", e.kind())))?
            .claims;

        if let Some(azp) = &claims.azp
            && !self
                .config
                .authorized_parties
                .iter()
                .any(|p| p == azp.trim_end_matches('/'))
        {
            return Err(AuthError::Invalid(
                "azp is not an authorized party".to_owned(),
            ));
        }
        if claims.sts.as_deref() == Some("pending") {
            return Err(AuthError::Invalid("session is pending".to_owned()));
        }
        claims.user.into_user()
    }
}
