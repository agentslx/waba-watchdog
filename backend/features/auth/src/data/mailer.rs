//! Login code email (infra-i18n text, infra-notifier SES), plus the access
//! token signer adapter and a dev-only log "mailer".

use std::sync::Arc;

use async_trait::async_trait;
use infra_auth::User;
use infra_auth::jwt::AccessTokenSigner;
use infra_i18n::{Args, Catalog, Locale};
use infra_notifier::{DeliveryError, Destination, Notification, Notifier, Severity};

use crate::domain::entities::login_code::CODE_TTL_SECS;
use crate::domain::repositories::{AccessTokens, CodeMailer, MailError, SigningError};

pub struct EmailCodeMailer {
    catalog: Arc<Catalog>,
    notifier: Arc<dyn Notifier>,
}

impl EmailCodeMailer {
    pub fn new(catalog: Arc<Catalog>, notifier: Arc<dyn Notifier>) -> Self {
        EmailCodeMailer { catalog, notifier }
    }
}

#[async_trait]
impl CodeMailer for EmailCodeMailer {
    async fn send_code(&self, email: &str, locale: &str, code: &str) -> Result<(), MailError> {
        let locale = Locale::from_tag(locale);
        let args = Args::new()
            .str("code", code)
            .num("minutes", (CODE_TTL_SECS / 60) as f64);
        let notification = Notification {
            title: self.catalog.render(locale, "login-code-subject", &args),
            body: self.catalog.render(locale, "login-code-body", &args),
            severity: Severity::Info,
            links: vec![],
        };
        self.notifier
            .send(
                &Destination::Email {
                    to: email.to_owned(),
                },
                &notification,
            )
            .await
            .map_err(|e| match e {
                DeliveryError::Retryable { reason, .. } => MailError::Retryable(reason),
                DeliveryError::Permanent { reason } => MailError::Permanent(reason),
            })
    }
}

/// Local dev without SES: writes the email to the log so the code can be
/// read. Refused in prod and on Lambda (see `config.rs`).
pub struct DevLogNotifier;

#[async_trait]
impl Notifier for DevLogNotifier {
    async fn send(&self, to: &Destination, n: &Notification) -> Result<(), DeliveryError> {
        tracing::warn!(?to, subject = %n.title, "DEV ONLY email (no SES_FROM_ADDRESS)");
        Ok(())
    }
}

pub struct SignedAccessTokens(pub AccessTokenSigner);

impl AccessTokens for SignedAccessTokens {
    fn issue(&self, user: &User, now: i64) -> Result<String, SigningError> {
        self.0.sign(user, now).map_err(SigningError)
    }

    fn ttl_secs(&self) -> i64 {
        self.0.ttl_secs()
    }
}
