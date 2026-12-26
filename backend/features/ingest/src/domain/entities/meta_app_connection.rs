//! The part of a Meta App Connection that `ingest` needs to accept webhooks.

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Decrypted view of one Meta App Connection. Holds the plain App Secret,
/// so it has no `Debug` and must never be logged.
pub struct MetaAppConnection {
    pub connection_id: String,
    pub workspace_id: String,
    /// Plain App Secret: HMAC key for `X-Hub-Signature-256`.
    pub app_secret: String,
    /// Hex SHA-256 of the verify token (see [`hash_verify_token`]).
    pub verify_token_sha256: String,
}

impl MetaAppConnection {
    /// Constant-time check of a presented verify token against the stored hash.
    pub fn verify_token_matches(&self, token: &str) -> bool {
        let presented = hash_verify_token(token);
        presented
            .as_bytes()
            .ct_eq(self.verify_token_sha256.as_bytes())
            .into()
    }
}

/// Verify tokens are random (>= 128 bits), so a plain SHA-256 is enough;
/// no slow password hash needed.
pub fn hash_verify_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}
