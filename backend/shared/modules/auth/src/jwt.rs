//! Our own access tokens: short-lived JWTs signed with Ed25519 (`EdDSA`),
//! via the `jsonwebtoken` crate (RustCrypto backend). No custom crypto.
//!
//! Token: header `{"alg":"EdDSA","typ":"JWT","kid":"<key id>"}`, claims
//! `iss`, `aud`, `sub` (internal user id), `email` (lowercased),
//! `email_verified` (always true: the email code proved it), `role`
//! (array, e.g. `["admin"]`), `amr` (RFC 8176, e.g. `["email","otp"]`;
//! `otp` = a second factor passed), `mfa_enrolled` (true when TOTP is set
//! up), `sid` (session id), `iat`, `exp`.
//!
//! Keys (infra-secrets, ADR-0009):
//! - `auth_signing_key` = `<kid>:<base64 PKCS#8 DER Ed25519 private key>`.
//!   Only the `auth` feature holds it ([`AccessTokenSigner`]).
//! - `auth_verification_keys` = `<kid>:<base64 32-byte public key>,...`.
//!   Every feature verifies with it ([`JwtVerifier`]). Rotation: add the new
//!   public key here first, then switch the signing key, then drop the old
//!   public key after one token lifetime. Runbook: `docs/runbooks/auth.md`.
//!
//! Verification: `alg` must be EdDSA, `kid` must be a known key, signature,
//! `iss`, `aud` exact; `exp` and `iat` against the injected clock with 5 s
//! leeway (so tests use a fake clock).

use std::collections::HashMap;
use std::fmt;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use infra_clock::SharedClock;
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header, encode,
};
use serde::{Deserialize, Serialize};

use crate::claims::UserClaims;
use crate::{AuthError, TokenVerifier, User};

const LEEWAY_SECS: i64 = 5;

/// `<kid>:<base64>` split, kid non-empty.
fn split_kid(entry: &str) -> Result<(&str, Vec<u8>), String> {
    let (kid, b64) = entry
        .trim()
        .split_once(':')
        .ok_or_else(|| "key must be \"<kid>:<base64>\"".to_owned())?;
    let kid = kid.trim();
    if kid.is_empty() {
        return Err("key id is empty".to_owned());
    }
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|_| format!("key {kid} is not base64"))?;
    Ok((kid, bytes))
}

/// The private signing key with its id. `Debug` never shows the key.
#[derive(Clone)]
pub struct SigningKey {
    kid: String,
    key: EncodingKey,
}

impl SigningKey {
    /// `<kid>:<base64 PKCS#8 DER>` (as printed by `make auth-keygen`).
    pub fn parse(value: &str) -> Result<Self, String> {
        let (kid, der) = split_kid(value)?;
        let key = EncodingKey::from_ed_der(&der);
        // Fail at cold start, not on the first sign-in.
        let probe = Header::new(Algorithm::EdDSA);
        encode(&probe, &serde_json::json!({}), &key)
            .map_err(|_| format!("key {kid} is not an Ed25519 PKCS#8 private key"))?;
        Ok(SigningKey {
            kid: kid.to_owned(),
            key,
        })
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SigningKey({}, ***)", self.kid)
    }
}

/// Public keys by id. Several during a rotation.
#[derive(Clone)]
pub struct VerificationKeys(HashMap<String, DecodingKey>);

impl VerificationKeys {
    /// `<kid>:<base64 32-byte Ed25519 public key>,...`.
    pub fn parse(value: &str) -> Result<Self, String> {
        let mut keys = HashMap::new();
        for entry in value.split(',').filter(|e| !e.trim().is_empty()) {
            let (kid, raw) = split_kid(entry)?;
            if raw.len() != 32 {
                return Err(format!("key {kid} is not a 32-byte Ed25519 public key"));
            }
            if keys
                .insert(kid.to_owned(), DecodingKey::from_ed_der(&raw))
                .is_some()
            {
                return Err(format!("key id {kid} appears twice"));
            }
        }
        if keys.is_empty() {
            return Err("no verification keys".to_owned());
        }
        Ok(VerificationKeys(keys))
    }
}

#[derive(Serialize)]
struct AccessClaims<'a> {
    iss: &'a str,
    aud: &'a str,
    sub: &'a str,
    email: &'a str,
    email_verified: bool,
    role: &'a [String],
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    amr: &'a [String],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mfa_enrolled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    sid: Option<&'a str>,
    iat: i64,
    exp: i64,
}

/// Issues access tokens (the `auth` feature only).
#[derive(Clone, Debug)]
pub struct AccessTokenSigner {
    key: SigningKey,
    issuer: String,
    audience: String,
    ttl_secs: i64,
}

impl AccessTokenSigner {
    pub fn new(key: SigningKey, issuer: &str, audience: &str, ttl_secs: i64) -> Self {
        AccessTokenSigner {
            key,
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            ttl_secs,
        }
    }

    pub fn ttl_secs(&self) -> i64 {
        self.ttl_secs
    }

    /// Token for `user`, valid from `now` for `ttl_secs`.
    pub fn sign(&self, user: &User, now: i64) -> Result<String, String> {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(self.key.kid.clone());
        let claims = AccessClaims {
            iss: &self.issuer,
            aud: &self.audience,
            sub: user.id.as_str(),
            email: &user.email,
            email_verified: user.email_verified,
            role: &user.roles,
            amr: &user.amr,
            mfa_enrolled: user.mfa_enrolled,
            sid: user.session_id.as_deref(),
            iat: now,
            exp: now + self.ttl_secs,
        };
        encode(&header, &claims, &self.key.key).map_err(|e| format!("signing failed: {e}"))
    }
}

#[derive(Clone)]
pub struct JwtConfig {
    /// Must equal the token `iss` (e.g. the public API origin).
    pub issuer: String,
    /// Must equal the token `aud`.
    pub audience: String,
    pub keys: VerificationKeys,
}

impl JwtConfig {
    /// `AUTH_ISSUER`, `AUTH_AUDIENCE` (env) and the secret
    /// `auth_verification_keys` (env `AUTH_VERIFICATION_KEYS` locally, SSM in AWS).
    pub async fn from_env() -> Result<Self, String> {
        let issuer = std::env::var("AUTH_ISSUER")
            .map_err(|_| "AUTH_ISSUER is not set (or use AUTH_MODE=dev locally)".to_owned())?;
        let audience =
            std::env::var("AUTH_AUDIENCE").map_err(|_| "AUTH_AUDIENCE is not set".to_owned())?;
        let secrets = infra_secrets::from_env().await;
        let keys = secrets
            .get(infra_secrets::names::AUTH_VERIFICATION_KEYS)
            .await
            .map_err(|e| e.to_string())?;
        Ok(JwtConfig {
            issuer,
            audience,
            keys: VerificationKeys::parse(&keys)?,
        })
    }
}

#[derive(Deserialize)]
struct VerifiedClaims {
    exp: i64,
    iat: i64,
    #[serde(flatten)]
    user: UserClaims,
}

pub struct JwtVerifier {
    config: JwtConfig,
    clock: SharedClock,
}

impl JwtVerifier {
    pub fn new(config: JwtConfig, clock: SharedClock) -> Self {
        JwtVerifier { config, clock }
    }
}

fn invalid(reason: &str) -> AuthError {
    AuthError::Invalid(reason.to_owned())
}

#[async_trait]
impl TokenVerifier for JwtVerifier {
    async fn verify(&self, token: &str) -> Result<User, AuthError> {
        let header = decode_header(token).map_err(|_| invalid("malformed token"))?;
        if header.alg != Algorithm::EdDSA {
            return Err(invalid("unexpected algorithm"));
        }
        let kid = header.kid.ok_or_else(|| invalid("token has no kid"))?;
        let key = self
            .config
            .keys
            .0
            .get(&kid)
            .ok_or_else(|| invalid("unknown signing key"))?;

        let mut validation = Validation::new(Algorithm::EdDSA);
        // Time is checked below against our clock.
        validation.validate_exp = false;
        validation.validate_nbf = false;
        validation.set_issuer(&[&self.config.issuer]);
        validation.set_audience(&[&self.config.audience]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        let claims = decode::<VerifiedClaims>(token, key, &validation)
            .map_err(|e| AuthError::Invalid(format!("{:?}", e.kind())))?
            .claims;

        let now = self.clock.now();
        if claims.exp + LEEWAY_SECS <= now {
            return Err(invalid("token expired"));
        }
        if claims.iat - LEEWAY_SECS > now {
            return Err(invalid("token issued in the future"));
        }
        claims.user.into_user()
    }
}
