//! What replaces a message recipient's phone number before anything is
//! stored or published (Privacy Policy: the number is used only to work
//! out the country). Pure: no I/O.
//!
//! - [`recipient_country`]: ISO 3166 alpha-2 from Google's libphonenumber
//!   metadata (`phonenumber` crate). `None` unless the number is valid for
//!   exactly one region: never guessed (e.g. an invalid `+1` number is not
//!   called `US`).
//! - [`PhoneHashKey::recipient_hash`]: the Recipient Hash, a keyed
//!   pseudonym for counting per recipient (Frequency-Cap Failures per user,
//!   service windows). `"<key version>:<hex>"`, the hex being the first
//!   16 bytes (128 bits) of HMAC-SHA256(key, workspace_id 0x00 digits).
//!   Keyed by Workspace, so the same person is not linkable across
//!   Workspaces. Without the key, phone numbers (low entropy) cannot be
//!   brute-forced from the hash.
//! - [`PhoneHashKey::message_id_hash`]: same scheme for Meta's message id
//!   (`wamid`), which often carries the number in base64.
//!
//! Rotation: one key at a time, no keyring. A new key (higher version)
//! changes every hash from then on, so per-recipient counts restart; they
//! only span short windows (15 min to a month). Message ids change too: a
//! status that arrives after the rotation for a message sent before it
//! looks like a new message (one extra status/billing record at most per
//! message in flight). The version prefix makes
//! hashes of different keys never equal. Runbook:
//! `docs/runbooks/phone-hash-key.md`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use sha2::Sha256;

/// Bytes of the HMAC kept in a Recipient Hash.
const HASH_BYTES: usize = 16;
const MIN_KEY_BYTES: usize = 32;

/// Secret `phone_hash_key`: `"<version>:<base64 of >= 32 random bytes>"`.
#[derive(Clone)]
pub struct PhoneHashKey {
    version: u32,
    key: Vec<u8>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("phone hash key must be \"<version>:<base64 of >= 32 bytes>\"")]
pub struct PhoneHashKeyError;

impl PhoneHashKey {
    pub fn parse(s: &str) -> Result<Self, PhoneHashKeyError> {
        let (version, key) = s.trim().split_once(':').ok_or(PhoneHashKeyError)?;
        let version = version.parse().map_err(|_| PhoneHashKeyError)?;
        let key = STANDARD.decode(key).map_err(|_| PhoneHashKeyError)?;
        if key.len() < MIN_KEY_BYTES {
            return Err(PhoneHashKeyError);
        }
        Ok(Self { version, key })
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// Recipient Hash of `recipient` (Meta's `recipient_id`, with or
    /// without `+`) within one Workspace.
    pub fn recipient_hash(&self, workspace_id: &str, recipient: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("HMAC takes any key size");
        mac.update(workspace_id.as_bytes());
        mac.update(&[0]);
        mac.update(normalized(recipient).as_bytes());
        let digest = mac.finalize().into_bytes();
        format!("{}:{}", self.version, hex::encode(&digest[..HASH_BYTES]))
    }

    /// Pseudonym of Meta's message id (`wamid`) within one Workspace. A
    /// wamid is base64 that often embeds the recipient's number, so it is
    /// never stored or published; this stable value replaces it (dedupe by
    /// `(wamid, status)` and per-message billing still match). Same shape
    /// as a Recipient Hash; the `wamid` 0x00 label separates the two
    /// domains, so a message id and a number never hash alike.
    pub fn message_id_hash(&self, workspace_id: &str, wamid: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("HMAC takes any key size");
        mac.update(MESSAGE_ID_LABEL);
        mac.update(workspace_id.as_bytes());
        mac.update(&[0]);
        mac.update(wamid.as_bytes());
        let digest = mac.finalize().into_bytes();
        format!("{}:{}", self.version, hex::encode(&digest[..HASH_BYTES]))
    }
}

/// Domain-separation prefix of [`PhoneHashKey::message_id_hash`].
const MESSAGE_ID_LABEL: &[u8] = b"wamid\0";

/// Never prints the key.
impl std::fmt::Debug for PhoneHashKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneHashKey")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// ISO 3166 alpha-2 country of a phone number in international form
/// (Meta sends digits without `+`); `None` if not certain.
pub fn recipient_country(recipient: &str) -> Option<String> {
    let digits = normalized(recipient);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = phonenumber::parse(None, format!("+{digits}")).ok()?;
    if !number.is_valid() {
        return None;
    }
    number.country().id().map(|id| id.as_ref().to_owned())
}

fn normalized(recipient: &str) -> &str {
    recipient.trim().trim_start_matches('+')
}
