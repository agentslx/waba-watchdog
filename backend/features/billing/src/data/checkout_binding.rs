//! `CheckoutBinding` with HMAC-SHA256 (secret `checkout_binding_key`).
//!
//! Token = `v1.<hex HMAC-SHA256(key, "workspace:" + workspace_id)>`. The
//! secret is a comma-separated list: the first key signs, every key
//! verifies (rotation: prepend a new key, drop the old one later; a
//! Subscription already bound to its Workspace keeps working without a
//! valid token, see `handle_payment_event`).

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::domain::repositories::CheckoutBinding;

const PREFIX: &str = "v1.";

pub struct HmacCheckoutBinding {
    keys: Vec<Vec<u8>>,
}

#[derive(Debug, thiserror::Error)]
#[error("checkout_binding_key: need at least one key of 32+ characters")]
pub struct KeyError;

impl HmacCheckoutBinding {
    /// `"<key>,<older key>,..."`; each key at least 32 characters.
    pub fn parse(keys: &str) -> Result<Self, KeyError> {
        let keys: Vec<Vec<u8>> = keys
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(|k| k.as_bytes().to_vec())
            .collect();
        if keys.is_empty() || keys.iter().any(|k| k.len() < 32) {
            return Err(KeyError);
        }
        Ok(Self { keys })
    }

    fn mac(key: &[u8], workspace_id: &str) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
        mac.update(b"workspace:");
        mac.update(workspace_id.as_bytes());
        mac
    }
}

impl CheckoutBinding for HmacCheckoutBinding {
    fn token(&self, workspace_id: &str) -> String {
        let tag = Self::mac(&self.keys[0], workspace_id)
            .finalize()
            .into_bytes();
        format!("{PREFIX}{}", hex::encode(tag))
    }

    fn verify(&self, workspace_id: &str, token: &str) -> bool {
        let Some(tag) = token.strip_prefix(PREFIX).and_then(|h| hex::decode(h).ok()) else {
            return false;
        };
        // Constant-time compare per key (`verify_slice`).
        self.keys
            .iter()
            .any(|k| Self::mac(k, workspace_id).verify_slice(&tag).is_ok())
    }
}
