//! Ops: grant or remove the platform `admin` role (`make make-admin`). A
//! not-yet-signed-up email gets its user now, so the first sign-in is
//! already an admin. Takes effect at the next refresh (<= 15 min).

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::user::{METHOD_EMAIL, UserRecord};
use crate::domain::repositories::{Ports, StorageError};
use crate::domain::usecases::verify_code::find_or_create_user;

#[derive(Debug, thiserror::Error)]
pub enum SetAdminError {
    #[error("malformed email")]
    InvalidEmail,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Ops: removes the TOTP factor of `email` (lost authenticator and recovery
/// codes). The user enrolls again at the next admin sign-in. `false` = the
/// user or factor did not exist.
pub async fn reset_mfa(ports: &Ports, email: &str) -> Result<bool, SetAdminError> {
    let email = normalize_email(email);
    let Some(user) = ports.users.by_identity(METHOD_EMAIL, &email).await? else {
        return Ok(false);
    };
    let had = ports.totp.get(&user.id).await?.is_some();
    ports.totp.delete(&user.id).await?;
    tracing::warn!(user_id = %user.id, "two-factor authentication reset by ops");
    Ok(had)
}

pub async fn set_admin(
    ports: &Ports,
    email: &str,
    admin: bool,
    now: i64,
) -> Result<UserRecord, SetAdminError> {
    let email = normalize_email(email);
    if check_email(&email) == EmailVerdict::Malformed {
        return Err(SetAdminError::InvalidEmail);
    }
    let (mut user, _) = find_or_create_user(ports, &email, now).await?;
    if user.is_admin() != admin {
        user.set_admin(admin);
        ports.users.save(&user).await?;
    }
    Ok(user)
}
