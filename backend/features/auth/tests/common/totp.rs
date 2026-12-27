//! What an authenticator app does: TOTP codes from the manual key.

use totp_rs::{Algorithm, Secret, Totp};

/// Raw secret from the base32 manual key.
pub fn secret_of(manual_key: &str) -> Vec<u8> {
    Secret::try_from_base32(manual_key)
        .unwrap()
        .as_ref()
        .to_vec()
}

fn totp(secret: &[u8]) -> Totp {
    totp_rs::Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_step_duration(30)
        .with_secret(secret.to_vec())
        .build()
        .unwrap()
}

/// The 6-digit code an app shows at `now`.
pub fn code(secret: &[u8], now: i64) -> String {
    totp(secret).generate(now as u64).to_string()
}
