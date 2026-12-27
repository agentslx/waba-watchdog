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
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, Method, header};
use infra_db::Db;
use infra_i18n::Catalog;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;
use crate::data::crypto::RealCrypto;
use crate::data::mailer::{EmailCodeMailer, SignedAccessTokens};
use crate::data::oidc::{OidcHttp, OidcProvider};
use crate::data::repository_impl::{
    DbChallenges, DbCodes, DbPendingLogins, DbRateLimiter, DbSessions, DbTotp, DbUsers,
};
use crate::data::totp::RealOtp;
use crate::domain::repositories::{CodeMailer, IdentityProvider, Ports, Providers};
use crate::presentation::lambda_handler::{self, AppState, CSRF_HEADER};
use infra_cipher::Cipher;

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
pub fn app(config: Config) -> Router {
    let catalog = Arc::new(Catalog::embedded().expect("embedded i18n catalog parses"));
    let mailer = Arc::new(EmailCodeMailer::new(catalog, config.notifier));
    let http = OidcHttp::new();
    let providers: Providers = Arc::new(
        config
            .oidc_providers
            .into_iter()
            .map(|p| {
                let name = p.name.clone();
                let provider = OidcProvider::new(p, &config.public_url, http.clone())
                    .expect("OIDC provider config");
                (name, Arc::new(provider) as Arc<dyn IdentityProvider>)
            })
            .collect(),
    );
    let state = AppState {
        ports: ports(
            config.db,
            config.signer,
            config.code_key,
            config.cipher,
            mailer,
            providers,
        ),
        verifier: config.verifier,
        clock: config.clock,
        allowed_origins: Arc::new(config.allowed_origins.clone()),
        cookie_same_site: Arc::from(config.cookie_same_site.as_str()),
    };
    // Behind the edge Worker this is dropped and replaced by the edge's CORS;
    // it makes local dev (app -> :8085 directly) work.
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static(CSRF_HEADER),
        ])
        .max_age(Duration::from_secs(600));
    lambda_handler::router(state).layer(cors)
}
