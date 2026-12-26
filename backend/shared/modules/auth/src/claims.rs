//! User claims in a session token. Clerk adds `email`, `email_verified` and
//! `role` through the session token customization in the runbook
//! (`docs/runbooks/clerk-setup.md`); dev tokens carry the same fields.

use serde::Deserialize;
use serde_json::Value;

use crate::{AuthError, User, UserId};

#[derive(Debug, Deserialize)]
pub(crate) struct UserClaims {
    pub sub: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: Option<Value>,
    /// `"admin"`, `["admin", ..]` or absent.
    #[serde(default)]
    pub role: Option<Value>,
}

impl UserClaims {
    pub fn into_user(self) -> Result<User, AuthError> {
        if self.sub.trim().is_empty() {
            return Err(AuthError::Invalid("empty sub".to_owned()));
        }
        let email = self
            .email
            .filter(|e| e.contains('@'))
            .ok_or_else(|| AuthError::Invalid("missing email claim".to_owned()))?;
        // Booleans may arrive as JSON bool or as "true" when a template
        // stringifies them.
        let email_verified = match self.email_verified {
            Some(Value::Bool(b)) => b,
            Some(Value::String(s)) => s == "true",
            _ => false,
        };
        let roles = match self.role {
            Some(Value::String(r)) => vec![r],
            Some(Value::Array(rs)) => rs
                .into_iter()
                .filter_map(|r| r.as_str().map(str::to_owned))
                .collect(),
            _ => vec![],
        };
        Ok(User::new(
            UserId::new(self.sub),
            &email,
            email_verified,
            roles,
        ))
    }
}
