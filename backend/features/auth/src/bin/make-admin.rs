//! Dev/ops tool (not a Lambda): grant or remove the platform `admin` role.
//!
//! `make make-admin EMAIL=ops@example.com` (local DynamoDB by default), or
//! against AWS: `DYNAMODB_TABLE=<table> AWS_PROFILE=... make make-admin EMAIL=...`.
//! `REMOVE=1` takes the role away. Creates the user if the email never
//! signed in. Applies at the user's next token refresh (<= 15 min).
//! `RESET_MFA=1` removes the user's TOTP factor (lost phone and recovery
//! codes); the admin portal then asks them to enroll again.

use std::sync::Arc;

use async_trait::async_trait;
use auth::data::crypto::RealCrypto;
use auth::domain::repositories::{CodeMailer, MailError};
use auth::domain::usecases::set_admin::{reset_mfa, set_admin};

/// The tool never sends email.
struct NoMail;

#[async_trait]
impl CodeMailer for NoMail {
    async fn send_code(&self, _: &str, _: &str, _: &str) -> Result<(), MailError> {
        Err(MailError::Permanent("make-admin sends no email".to_owned()))
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let email = args
        .next()
        .ok_or("usage: make-admin <email> [--remove | --reset-mfa]")?;
    let flag = args.next();
    let db = infra_db::DbConfig::from_env()?
        .connect()
        .await
        .map_err(|e| e.to_string())?;
    // The signer and code key are not used by this tool; fixed throwaway values.
    let signer = infra_auth::jwt::AccessTokenSigner::new(
        infra_auth::jwt::SigningKey::parse(
            "unused:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C",
        )?,
        "unused",
        "unused",
        1,
    );
    let ports = auth::ports(
        db,
        signer,
        Arc::new(RealCrypto::new(vec![0; 32])?),
        cipher_from_env().await?,
        Arc::new(NoMail),
        Default::default(),
    );
    let now = infra_clock::Clock::now(&infra_clock::SystemClock);
    if flag.as_deref() == Some("--reset-mfa") {
        let had = reset_mfa(&ports, &email).await.map_err(|e| e.to_string())?;
        println!(
            "{email}: two-factor authentication {}",
            if had { "removed" } else { "was not set up" }
        );
        return Ok(());
    }
    let admin = flag.as_deref() != Some("--remove");
    let user = set_admin(&ports, &email, admin, now)
        .await
        .map_err(|e| e.to_string())?;
    println!("{} ({}): roles {:?}", user.email, user.id, user.roles);
    Ok(())
}

/// The TOTP table needs the same keyring as the `auth` Lambda
/// (`CIPHER_MASTER_KEYS` locally, SSM with `SSM_PREFIX`).
async fn cipher_from_env() -> Result<Arc<dyn infra_cipher::Cipher>, String> {
    let keys = infra_secrets::from_env()
        .await
        .get(infra_secrets::names::CIPHER_MASTER_KEYS)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(
        infra_cipher::Keyring::parse(&keys).map_err(|e| e.to_string())?,
    ))
}
