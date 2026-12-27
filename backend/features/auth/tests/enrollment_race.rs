//! Seam 2: a late "set up" (second tab, double click) never replaces a
//! factor that a parallel confirm just enabled (BS-04).

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use auth::data::crypto::RealCrypto;
use auth::domain::entities::mfa::TotpFactor;
use auth::domain::repositories::{
    CodeMailer, MailError, Ports, Revision, StorageError, Stored, TotpRepository,
};
use auth::domain::usecases::mfa::{self, MfaError};
use common::T0;
use infra_db::Db;

struct NoMail;

#[async_trait]
impl CodeMailer for NoMail {
    async fn send_code(&self, _: &str, _: &str, _: &str) -> Result<(), MailError> {
        unreachable!()
    }
}

/// The real repository, but right before the first pending write a
/// parallel confirm enables the stored factor.
struct ConfirmInBetween {
    inner: Arc<dyn TotpRepository>,
    fired: AtomicBool,
}

#[async_trait]
impl TotpRepository for ConfirmInBetween {
    async fn get(&self, user_id: &str) -> Result<Option<Stored<TotpFactor>>, StorageError> {
        self.inner.get(user_id).await
    }
    async fn is_enabled(&self, user_id: &str) -> Result<bool, StorageError> {
        self.inner.is_enabled(user_id).await
    }
    async fn put_pending(
        &self,
        factor: &TotpFactor,
        replacing: Option<&Revision>,
    ) -> Result<bool, StorageError> {
        if !self.fired.swap(true, Ordering::SeqCst) {
            let stored = self.inner.get(&factor.user_id).await?.unwrap();
            let mut enabled = stored.value.clone();
            enabled.enabled = true;
            enabled.pending_expires_at = None;
            assert!(self.inner.update(&enabled, &stored.revision).await?);
        }
        self.inner.put_pending(factor, replacing).await
    }
    async fn update(&self, f: &TotpFactor, r: &Revision) -> Result<bool, StorageError> {
        self.inner.update(f, r).await
    }
    async fn delete(&self, user_id: &str) -> Result<(), StorageError> {
        self.inner.delete(user_id).await
    }
}

fn ports() -> Ports {
    auth::ports(
        Db::memory(),
        infra_auth::jwt::AccessTokenSigner::new(
            infra_auth::jwt::SigningKey::parse(
                "t1:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C",
            )
            .unwrap(),
            common::ISSUER,
            common::AUDIENCE,
            900,
        ),
        Arc::new(RealCrypto::new(b"fake-code-key-for-tests-only-32b".to_vec()).unwrap()),
        Arc::new(
            infra_cipher::Keyring::parse("1:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=").unwrap(),
        ),
        Arc::new(NoMail),
        Default::default(),
    )
}

#[tokio::test]
async fn a_late_enrollment_start_keeps_the_factor_a_parallel_confirm_enabled() {
    let mut ports = ports();
    // Tab A started an enrollment.
    mfa::start_enrollment(&ports, "u1", "ann@acme.example", T0)
        .await
        .unwrap();
    ports.totp = Arc::new(ConfirmInBetween {
        inner: ports.totp.clone(),
        fired: AtomicBool::new(false),
    });

    // Tab B restarts it; tab A's confirm lands between B's read and write.
    let res = mfa::start_enrollment(&ports, "u1", "ann@acme.example", T0 + 1).await;
    assert!(matches!(res, Err(MfaError::AlreadyEnabled)), "{res:?}");
    let status = mfa::status(&ports, "u1").await.unwrap();
    assert!(status.enabled, "the enabled factor was not replaced");
}

#[tokio::test]
async fn restarting_an_unconfirmed_enrollment_still_works() {
    let ports = ports();
    let first = mfa::start_enrollment(&ports, "u1", "ann@acme.example", T0)
        .await
        .unwrap();
    let second = mfa::start_enrollment(&ports, "u1", "ann@acme.example", T0 + 1)
        .await
        .unwrap();
    assert_ne!(first.manual_key, second.manual_key);
}
