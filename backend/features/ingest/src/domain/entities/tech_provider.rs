//! Tech Provider Data Mode: the product's own Meta app. Users connect
//! through Meta's Embedded Signup; Meta sends the webhooks of every WABA
//! connected this way to one URL, signed with the product's App Secret, and
//! we route each entry to the Workspace that holds its WABA.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::domain::entities::connection::is_meta_id;
use crate::domain::entities::meta_app_connection::hash_verify_token;

/// The product's own Meta app (config `META_APP_ID`, secrets
/// `meta_app_secret` and `meta_webhook_verify_token`). Holds the plain App
/// Secret: no `Debug`, never logged.
pub struct ProductApp {
    pub app_id: String,
    /// HMAC key of the app's webhooks and client secret of the code exchange.
    pub app_secret: String,
    verify_token_sha256: String,
}

impl ProductApp {
    pub fn new(app_id: &str, app_secret: &str, verify_token: &str) -> Self {
        ProductApp {
            app_id: app_id.to_owned(),
            app_secret: app_secret.to_owned(),
            verify_token_sha256: hash_verify_token(verify_token),
        }
    }

    /// Constant-time check of the verify token Meta presents.
    pub fn verify_token_matches(&self, token: &str) -> bool {
        hash_verify_token(token)
            .as_bytes()
            .ct_eq(self.verify_token_sha256.as_bytes())
            .into()
    }
}

/// The authorization code `FB.login` returns at the end of Embedded
/// Signup. Single use, short lived; no `Debug`, never logged.
pub struct SignupCode(String);

impl SignupCode {
    /// Trimmed, 1..=4096 visible ASCII characters.
    pub fn parse(raw: &str) -> Option<Self> {
        let code = raw.trim();
        let ok = (1..=4096).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| SignupCode(code.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// Entries of a `whatsapp_business_account` webhook with their WABA id
/// (`entry[].id`), in order. Entries without a valid WABA id, other
/// objects and unreadable bodies give nothing.
pub fn split_by_waba(body: &str) -> Vec<(String, Value)> {
    let Ok(mut root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    if root["object"] != "whatsapp_business_account" {
        return Vec::new();
    }
    let Some(entries) = root.get_mut("entry").and_then(Value::as_array_mut) else {
        return Vec::new();
    };
    entries
        .drain(..)
        .filter_map(|entry| {
            let id = match &entry["id"] {
                Value::String(s) => s.clone(),
                Value::Number(n) if n.is_u64() => n.to_string(),
                _ => return None,
            };
            is_meta_id(&id).then_some((id, entry))
        })
        .collect()
}

/// A webhook body with these entries (one Meta App Connection's part).
/// Deterministic, so a retried delivery gives the same bytes (dedupe).
pub fn payload_of(entries: &[Value]) -> String {
    json!({ "object": "whatsapp_business_account", "entry": entries }).to_string()
}

/// Dedupe key of a part: sha256 of its bytes.
pub fn part_sha256(part: &str) -> String {
    hex::encode(Sha256::digest(part.as_bytes()))
}
