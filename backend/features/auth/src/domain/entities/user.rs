//! Our user record and its Login Identities (CONTEXT.md: Login Identity).

use shared_entities::user::ADMIN_ROLE;
use shared_entities::{User, UserId};

/// Login Identity method for the email code.
pub const METHOD_EMAIL: &str = "email";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRecord {
    /// Internal id (UUID). Never derived from a provider id.
    pub id: String,
    /// Normalized email (trimmed, lowercased).
    pub email: String,
    /// Platform roles (`admin`). Set by the ops command `make make-admin`.
    pub roles: Vec<String>,
    pub created_at: i64,
}

impl UserRecord {
    /// The identity other features see (claims of the access token).
    /// Every email here was proven by a code, so it is verified.
    pub fn to_user(&self) -> User {
        User::new(UserId::new(&self.id), &self.email, true, self.roles.clone())
    }

    pub fn is_admin(&self) -> bool {
        self.roles.iter().any(|r| r == ADMIN_ROLE)
    }

    pub fn set_admin(&mut self, admin: bool) {
        self.roles.retain(|r| r != ADMIN_ROLE);
        if admin {
            self.roles.push(ADMIN_ROLE.to_owned());
        }
    }
}

/// One way a user proves who they are: (method, subject) -> user id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginIdentity {
    pub method: String,
    /// Method-specific id; for `email` the normalized address.
    pub subject: String,
    pub user_id: String,
    pub created_at: i64,
}
