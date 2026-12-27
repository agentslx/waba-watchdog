//! RFC 6238 TOTP with the `totp-rs` crate: SHA-1, 6 digits, 30 s steps,
//! one step of skew either way (what every authenticator app does). Codes
//! are compared in constant time by the crate (`Token` equality). The crate
//! returns the matched step; the domain refuses steps already used.

use totp_rs::{Algorithm, Builder, Secret, Totp};

use crate::domain::repositories::{Otp, OtpError};

/// Random secret length (RFC 4226 recommends 160 bits).
const SECRET_LEN: usize = 20;

pub struct RealOtp {
    /// Shown in the authenticator app (`issuer` of the `otpauth://` URI).
    issuer: String,
}

impl RealOtp {
    pub fn new(issuer: &str) -> Self {
        RealOtp {
            issuer: issuer.to_owned(),
        }
    }

    fn totp(&self, secret: &[u8], account: &str) -> Result<Totp, String> {
        Builder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(6)
            .with_step_duration(30)
            .with_skew(1)
            .with_secret(secret.to_vec())
            .with_issuer(Some(self.issuer.as_str()))
            .with_account_name(account.replace(':', ""))
            .build()
            .map_err(|e| format!("TOTP setup: {e:?}"))
    }
}

impl Otp for RealOtp {
    fn new_secret(&self) -> Vec<u8> {
        let mut bytes = [0u8; SECRET_LEN];
        rand::fill(&mut bytes);
        bytes.to_vec()
    }

    fn uri(&self, secret: &[u8], account: &str) -> Result<String, OtpError> {
        self.totp(secret, account)
            .map_err(OtpError)?
            .to_url()
            .map_err(|e| OtpError(format!("otpauth URI: {e:?}")))
    }

    fn manual_key(&self, secret: &[u8]) -> String {
        Secret::from(secret.to_vec()).to_base32()
    }

    fn matching_step(&self, secret: &[u8], code: &str, now: i64) -> Option<i64> {
        let totp = self.totp(secret, "").ok()?;
        let now = u64::try_from(now).ok()?;
        totp.check(code, now).and_then(|s| i64::try_from(s).ok())
    }
}
