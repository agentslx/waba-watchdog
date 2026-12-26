//! Credential encryption at rest (Meta app secrets, system user tokens).
//!
//! Pure crate: no AWS, no I/O. The master keys come from `infra-secrets`
//! (secret `cipher_master_keys`) in the composition root.
//!
//! Scheme (impl `aes-gcm`, [`Keyring`]): AES-256-GCM envelope.
//! - Per value, a fresh random 256-bit data key encrypts the plaintext
//!   (random 96-bit nonce, AAD = [`Aad`]).
//! - The data key is encrypted ("wrapped") with the current master key
//!   (random 96-bit nonce, AAD = [`Aad`] + key version).
//! - [`Sealed`] stores `key_version` + one base64 blob:
//!   `wrap_nonce(12) | wrapped_key(32+16 tag) | nonce(12) | ciphertext+tag(16)`.
//! - Rotation: add a new version to the keyring; new values use the highest
//!   version, old values still open with their own version. Re-seal to retire
//!   an old key.
//!
//! AAD binds a ciphertext to where it belongs (e.g. workspace id, connection
//! id, field name), so a value copied to another row or field fails to open.
//! Parts are length-prefixed, so `["a|b","c"]` and `["a","b|c"]` differ.
//!
//! ```
//! use infra_cipher::{Aad, Cipher, Keyring};
//! let keyring = Keyring::parse("1:AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=").unwrap();
//! let aad = Aad::new(&["ws-1", "conn-1", "app_secret"]);
//! let sealed = keyring.seal(b"secret", &aad).unwrap();
//! assert_eq!(keyring.open(&sealed, &aad).unwrap(), b"secret");
//! ```

#[cfg(feature = "aes-gcm")]
mod envelope;

#[cfg(feature = "aes-gcm")]
pub use envelope::Keyring;

use serde::{Deserialize, Serialize};

/// Encrypts and decrypts small secrets, bound to an [`Aad`].
pub trait Cipher: Send + Sync {
    fn seal(&self, plaintext: &[u8], aad: &Aad) -> Result<Sealed, Error>;
    fn open(&self, sealed: &Sealed, aad: &Aad) -> Result<Vec<u8>, Error>;
}

/// Additional authenticated data: not secret, but must match on open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aad(Vec<u8>);

impl Aad {
    /// Each part is length-prefixed (u32 big endian) before concatenation.
    pub fn new(parts: &[&str]) -> Self {
        let mut bytes = Vec::new();
        for part in parts {
            bytes.extend_from_slice(&(part.len() as u32).to_be_bytes());
            bytes.extend_from_slice(part.as_bytes());
        }
        Aad(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A sealed value as stored in the db.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    /// Master key version that wrapped the data key.
    pub key_version: u32,
    /// Base64 (standard) blob, layout in the crate doc.
    pub ciphertext: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// The keyring string is malformed (never echoes key material).
    #[error("invalid keyring: {0}")]
    InvalidKeyring(String),
    /// The value was sealed with a key version this keyring does not hold.
    #[error("unknown key version {0}")]
    UnknownKeyVersion(u32),
    /// Wrong key, wrong AAD, or tampered/malformed ciphertext.
    #[error("decryption failed")]
    Decrypt,
    #[error("encryption failed")]
    Encrypt,
}
