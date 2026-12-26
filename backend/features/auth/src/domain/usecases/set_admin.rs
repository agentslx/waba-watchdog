//! Ops: grant or remove the platform `admin` role (`make make-admin`). A
//! not-yet-signed-up email gets its user now, so the first sign-in is
//! already an admin. Takes effect at the next refresh (<= 15 min).

use shared_entities::email_policy::{EmailVerdict, check_email, normalize_email};

use crate::domain::entities::user::UserRecord;
use crate::domain::repositories::{Ports, StorageError};
use crate::domain::usecases::verify_code::find_or_create_user;

#[derive(Debug, thiserror::Error)]
pub enum SetAdminError {
    #[error("malformed email")]
    InvalidEmail,
    #[error(transparent)]
    Storage(#[from] StorageError),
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
