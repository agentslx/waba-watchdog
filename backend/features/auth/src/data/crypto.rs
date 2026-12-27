//! Randomness and hashing with vetted crates only:
//! - `rand::rng()` (ChaCha CSPRNG seeded from the OS) for codes and tokens,
//!   uniform ranges without modulo bias (`random_range`).
//! - Codes: HMAC-SHA-256 keyed with the secret `auth_code_key`, over
//!   `email \0 code`, so a leaked table cannot be brute-forced offline
//!   without the key. Compared with `Mac::verify_slice` (constant time).
//! - Refresh tokens: 32 random bytes, base64url; stored as SHA-256 (the
//!   token has full entropy, so no key is needed).
//! - Recovery codes (second factor): 10 chars from a 31-letter alphabet
//!   without look-alikes (~49 bits); stored as HMAC-SHA-256 over
//!   `"recovery" \0 user_id \0 code`, compared in constant time.
//! - Known Device tokens: `<128-bit random id>.<HMAC-SHA-256 over "device"
//!   \0 email \0 id>` (base64url). Stateless: the MAC binds the id to the
//!   email, so a token cannot be made for another email without the key.
//!   It only grants a separate `request-code` budget, never a session.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::domain::repositories::Crypto;

type HmacSha256 = Hmac<Sha256>;

/// Recovery code letters: lowercase + digits without 0/o, 1/l/i (31).
const RECOVERY_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// Minimum code key length (bytes).
pub const MIN_CODE_KEY_LEN: usize = 32;

pub struct RealCrypto {
    code_key: Vec<u8>,
}

impl RealCrypto {
    pub fn new(code_key: Vec<u8>) -> Result<Self, String> {
        if code_key.len() < MIN_CODE_KEY_LEN {
            return Err(format!(
                "auth_code_key must be at least {MIN_CODE_KEY_LEN} bytes"
            ));
        }
        Ok(RealCrypto { code_key })
    }

    fn recovery_mac(&self, user_id: &str, code: &str) -> HmacSha256 {
        let mut mac =
            HmacSha256::new_from_slice(&self.code_key).expect("HMAC takes keys of any length");
        mac.update(b"recovery\0");
        mac.update(user_id.as_bytes());
        mac.update(&[0]);
        mac.update(code.as_bytes());
        mac
    }

    fn device_mac(&self, email: &str, id: &str) -> HmacSha256 {
        let mut mac =
            HmacSha256::new_from_slice(&self.code_key).expect("HMAC takes keys of any length");
        mac.update(b"device\0");
        mac.update(email.as_bytes());
        mac.update(&[0]);
        mac.update(id.as_bytes());
        mac
    }

    fn mac(&self, email: &str, code: &str) -> HmacSha256 {
        let mut mac =
            HmacSha256::new_from_slice(&self.code_key).expect("HMAC takes keys of any length");
        mac.update(email.as_bytes());
        mac.update(&[0]);
        mac.update(code.as_bytes());
        mac
    }
}

impl Crypto for RealCrypto {
    fn new_code(&self) -> String {
        format!("{:06}", rand::random_range(0..1_000_000u32))
    }

    fn hash_code(&self, email: &str, code: &str) -> String {
        hex::encode(self.mac(email, code).finalize().into_bytes())
    }

    fn code_matches(&self, email: &str, code: &str, hash: &str) -> bool {
        match hex::decode(hash) {
            Ok(expected) => self.mac(email, code).verify_slice(&expected).is_ok(),
            Err(_) => false,
        }
    }

    fn new_refresh_token(&self) -> String {
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes);
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn hash_token(&self, token: &str) -> String {
        hex::encode(Sha256::digest(token.as_bytes()))
    }

    fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn new_recovery_code(&self) -> String {
        (0..10)
            .map(|_| RECOVERY_ALPHABET[rand::random_range(0..RECOVERY_ALPHABET.len())] as char)
            .collect()
    }

    fn hash_recovery_code(&self, user_id: &str, code: &str) -> String {
        hex::encode(self.recovery_mac(user_id, code).finalize().into_bytes())
    }

    fn recovery_code_matches(&self, user_id: &str, code: &str, hash: &str) -> bool {
        match hex::decode(hash) {
            Ok(expected) => self
                .recovery_mac(user_id, code)
                .verify_slice(&expected)
                .is_ok(),
            Err(_) => false,
        }
    }

    fn new_device_token(&self, email: &str) -> String {
        let mut bytes = [0u8; 16];
        rand::fill(&mut bytes);
        let id = URL_SAFE_NO_PAD.encode(bytes);
        let mac = URL_SAFE_NO_PAD.encode(self.device_mac(email, &id).finalize().into_bytes());
        format!("{id}.{mac}")
    }

    fn device_id(&self, email: &str, token: &str) -> Option<String> {
        if token.len() > MAX_DEVICE_TOKEN_LEN {
            return None;
        }
        let (id, mac) = token.split_once('.')?;
        let expected = URL_SAFE_NO_PAD.decode(mac).ok()?;
        self.device_mac(email, id)
            .verify_slice(&expected)
            .is_ok()
            .then(|| id.to_owned())
    }
}

/// Known Device tokens are `<22 chars>.<43 chars>`; anything much longer
/// is not looked at.
const MAX_DEVICE_TOKEN_LEN: usize = 128;
