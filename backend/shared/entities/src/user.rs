//! A signed-in person, as our own auth (the `auth` feature) knows them.
//!
//! Built by `infra-auth` from a verified session token and handed to
//! features. Workspace membership is not part of it (see the `workspace`
//! feature's Member).

use std::fmt;

/// Internal user id (issued by the `auth` feature on first sign-in, a UUID
/// today). Opaque string: never parse it or assume a format.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserId(String);

impl UserId {
    pub fn new(id: impl Into<String>) -> Self {
        UserId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Platform role that grants the admin portal and admin APIs.
pub const ADMIN_ROLE: &str = "admin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    /// Primary email, trimmed and lowercased.
    pub email: String,
    /// The email was verified (a code sent to the inbox was entered).
    pub email_verified: bool,
    /// Platform roles stored on our user record (e.g. `admin`). Not
    /// Workspace roles: those live on the Member.
    pub roles: Vec<String>,
}

impl User {
    pub fn new(id: UserId, email: &str, email_verified: bool, roles: Vec<String>) -> Self {
        User {
            id,
            email: email.trim().to_lowercase(),
            email_verified,
            roles,
        }
    }

    pub fn is_admin(&self) -> bool {
        self.roles.iter().any(|r| r == ADMIN_ROLE)
    }

    /// Part after the last `@`, if any (`"a@b.example"` -> `"b.example"`).
    pub fn email_domain(&self) -> Option<&str> {
        self.email
            .rsplit_once('@')
            .map(|(_, d)| d)
            .filter(|d| !d.is_empty())
    }
}
