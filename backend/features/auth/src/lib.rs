//! `auth` Lambda: our own login (ADR-0009). Email code sign-up / sign-in,
//! Google (OIDC), TOTP two-factor authentication, access tokens (EdDSA JWT,
//! 15 min) and rotating refresh cookies.
//! Routes: `presentation/lambda_handler.rs`.
//!
//! Layers: `presentation` (HTTP) -> `domain` (use cases, ports) <- `data`
//! (tables, crypto, email). `domain` depends on no infra crate.

pub mod config;
pub mod data;
pub mod domain;
pub mod presentation;

use std::sync::Arc;

use axum::Router;
use infra_auth::SharedVerifier;
use infra_cipher::Cipher;
use infra_clock::SharedClock;
use infra_db::Db;
use infra_i18n::Catalog;
use infra_notifier::Notifier;

use crate::config::OidcProviderConfig;
use crate::data::crypto::RealCrypto;
use crate::data::mailer::{EmailCodeMailer, SignedAccessTokens};
use crate::data::oidc::{OidcHttp, OidcProvider};
use crate::data::repository_impl::{
    DbChallenges, DbCodes, DbPendingLogins, DbRateLimiter, DbSessions, DbTotp, DbUsers,
};
use crate::data::totp::RealOtp;
use crate::domain::repositories::{CodeMailer, IdentityProvider, Ports, Providers};
use crate::presentation::lambda_handler::{self, AppState};

/// Live handles and resolved settings the feature runs on. `main.rs` builds
/// it with [`Infra::from_config`]; tests build it directly (in-memory db,
/// `FakeClock`, `RecordingNotifier`, fake keys).
pub struct Infra {
    pub db: Db,
    pub clock: SharedClock,
    /// The shared outbound client (`infra_http::client`; OIDC calls).
    pub http: infra_http::Client,
    /// Email notifier (SES in AWS).
    pub notifier: Arc<dyn Notifier>,
    pub signer: infra_auth::jwt::AccessTokenSigner,
    /// Checks our own access tokens (two-factor settings routes).
    pub verifier: SharedVerifier,
    /// Seals TOTP secrets at rest.
    pub cipher: Arc<dyn Cipher>,
    /// HMAC key for login codes.
    pub code_key: Vec<u8>,
    /// Exact origins allowed to call (CSRF check, OIDC `return_to`).
    pub allowed_origins: Vec<String>,
    /// `Strict` | `Lax` | `None`.
    pub cookie_same_site: String,
    /// OIDC providers ("Continue with Google").
    pub oidc_providers: Vec<OidcProviderConfig>,
    /// Public origin of this API (OIDC redirect URIs).
    pub public_url: String,
}

/// Ports over `db` with the real crypto, cipher (TOTP secrets) and token signer.
pub fn ports(
    db: Db,
    signer: infra_auth::jwt::AccessTokenSigner,
    code_key: Vec<u8>,
    cipher: Arc<dyn Cipher>,
    mailer: Arc<dyn CodeMailer>,
    providers: Providers,
) -> Ports {
    Ports {
        users: Arc::new(DbUsers::new(db.clone())),
        codes: Arc::new(DbCodes::new(db.clone())),
        sessions: Arc::new(DbSessions::new(db.clone())),
        limiter: Arc::new(DbRateLimiter::new(db.clone())),
        pending_logins: Arc::new(DbPendingLogins::new(db.clone())),
        totp: Arc::new(DbTotp::new(db.clone(), cipher)),
        challenges: Arc::new(DbChallenges::new(db)),
        otp: Arc::new(RealOtp::new(config::TOTP_ISSUER)),
        providers,
        crypto: Arc::new(RealCrypto::new(code_key).expect("auth_code_key too short")),
        tokens: Arc::new(SignedAccessTokens(signer)),
        mailer,
    }
}

/// Composition root: used by `main.rs` and Seam-1 tests.
pub fn app(infra: Infra) -> Router {
    let catalog = Arc::new(Catalog::embedded().expect("embedded i18n catalog parses"));
    let mailer = Arc::new(EmailCodeMailer::new(catalog, infra.notifier));
    let http = OidcHttp::new(infra.http);
    let providers: Providers = Arc::new(
        infra
            .oidc_providers
            .into_iter()
            .map(|p| {
                let name = p.name.clone();
                let provider = OidcProvider::new(p, &infra.public_url, http.clone())
                    .expect("OIDC provider config");
                (name, Arc::new(provider) as Arc<dyn IdentityProvider>)
            })
            .collect(),
    );
    let state = AppState {
        ports: ports(
            infra.db,
            infra.signer,
            infra.code_key,
            infra.cipher,
            mailer,
            providers,
        ),
        verifier: infra.verifier,
        clock: infra.clock,
        allowed_origins: Arc::new(infra.allowed_origins),
        cookie_same_site: Arc::from(infra.cookie_same_site.as_str()),
    };
    lambda_handler::router(state)
}
