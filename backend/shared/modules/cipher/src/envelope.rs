//! AES-256-GCM envelope impl. Layout and scheme: see the crate doc.

use std::collections::BTreeMap;
use std::fmt;

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::{Aad, Cipher, Error, Sealed};

const NONCE: usize = 12;
const TAG: usize = 16;
const WRAPPED_KEY: usize = 32 + TAG;

/// Versioned master keys. Seals with the highest version, opens any held one.
#[derive(Clone)]
pub struct Keyring {
    keys: BTreeMap<u32, Key<Aes256Gcm>>,
}

impl fmt::Debug for Keyring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyring")
            .field("versions", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Keyring {
    /// Parses `"<version>:<base64 32-byte key>,..."`, e.g. `"2:...,1:..."`.
    /// Whitespace around entries is ignored. Versions must be unique and > 0.
    pub fn parse(spec: &str) -> Result<Self, Error> {
        let mut keys = BTreeMap::new();
        for entry in spec.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let (version, key) = entry
                .split_once(':')
                .ok_or_else(|| Error::InvalidKeyring("entry must be <version>:<key>".into()))?;
            let version: u32 = version
                .trim()
                .parse()
                .ok()
                .filter(|v| *v > 0)
                .ok_or_else(|| Error::InvalidKeyring("version must be a number > 0".into()))?;
            let bytes = STANDARD
                .decode(key.trim())
                .map_err(|_| Error::InvalidKeyring(format!("key {version} is not base64")))?;
            if bytes.len() != 32 {
                return Err(Error::InvalidKeyring(format!(
                    "key {version} must be 32 bytes"
                )));
            }
            if keys
                .insert(version, *Key::<Aes256Gcm>::from_slice(&bytes))
                .is_some()
            {
                return Err(Error::InvalidKeyring(format!(
                    "duplicate version {version}"
                )));
            }
        }
        if keys.is_empty() {
            return Err(Error::InvalidKeyring("no keys".into()));
        }
        Ok(Keyring { keys })
    }

    /// Version used by [`Cipher::seal`].
    pub fn current_version(&self) -> u32 {
        *self
            .keys
            .keys()
            .next_back()
            .expect("keyring is never empty")
    }
}

fn wrap_aad(aad: &Aad, version: u32) -> Vec<u8> {
    let mut bytes = aad.as_bytes().to_vec();
    bytes.extend_from_slice(&version.to_be_bytes());
    bytes
}

impl Cipher for Keyring {
    fn seal(&self, plaintext: &[u8], aad: &Aad) -> Result<Sealed, Error> {
        let version = self.current_version();
        let master = Aes256Gcm::new(&self.keys[&version]);

        let data_key = Aes256Gcm::generate_key(OsRng);
        let nonce = Aes256Gcm::generate_nonce(OsRng);
        let ciphertext = Aes256Gcm::new(&data_key)
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Error::Encrypt)?;

        let wrap_nonce = Aes256Gcm::generate_nonce(OsRng);
        let wrapped = master
            .encrypt(
                &wrap_nonce,
                Payload {
                    msg: data_key.as_slice(),
                    aad: &wrap_aad(aad, version),
                },
            )
            .map_err(|_| Error::Encrypt)?;

        let mut blob = Vec::with_capacity(NONCE * 2 + WRAPPED_KEY + ciphertext.len());
        blob.extend_from_slice(&wrap_nonce);
        blob.extend_from_slice(&wrapped);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ciphertext);
        Ok(Sealed {
            key_version: version,
            ciphertext: STANDARD.encode(blob),
        })
    }

    fn open(&self, sealed: &Sealed, aad: &Aad) -> Result<Vec<u8>, Error> {
        let master_key = self
            .keys
            .get(&sealed.key_version)
            .ok_or(Error::UnknownKeyVersion(sealed.key_version))?;
        let blob = STANDARD
            .decode(&sealed.ciphertext)
            .map_err(|_| Error::Decrypt)?;
        if blob.len() < NONCE * 2 + WRAPPED_KEY + TAG {
            return Err(Error::Decrypt);
        }
        let (wrap_nonce, rest) = blob.split_at(NONCE);
        let (wrapped, rest) = rest.split_at(WRAPPED_KEY);
        let (nonce, ciphertext) = rest.split_at(NONCE);

        let data_key = Aes256Gcm::new(master_key)
            .decrypt(
                Nonce::from_slice(wrap_nonce),
                Payload {
                    msg: wrapped,
                    aad: &wrap_aad(aad, sealed.key_version),
                },
            )
            .map_err(|_| Error::Decrypt)?;
        Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&data_key))
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| Error::Decrypt)
    }
}
