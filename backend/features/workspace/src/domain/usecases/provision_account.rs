//! First login: give a verified, non-disposable user a Workspace with
//! themselves as owner Member. Idempotent, also under concurrent calls.

use shared_entities::User;

use crate::domain::entities::account::Account;
use crate::domain::entities::email_policy::{EmailVerdict, check_email};
use crate::domain::entities::workspace::WorkspaceSettings;
use crate::domain::repositories::{AccountRepository, CreateOutcome, StorageError};

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    #[error("email is from a disposable domain")]
    DisposableEmail,
    #[error("email is not verified")]
    EmailNotVerified,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Returns the user's account, creating it on first call.
pub async fn provision_account(
    user: &User,
    accounts: &dyn AccountRepository,
    now: i64,
) -> Result<Account, ProvisionError> {
    if check_email(&user.email) == EmailVerdict::Disposable {
        return Err(ProvisionError::DisposableEmail);
    }
    if let Some(account) = accounts.find(&user.id).await? {
        return Ok(account);
    }
    if !user.email_verified {
        return Err(ProvisionError::EmailNotVerified);
    }
    match accounts
        .create_with_owner_workspace(user, WorkspaceSettings::default(), now)
        .await?
    {
        CreateOutcome::Created(account) => {
            let account = *account;
            tracing::info!(workspace_id = %account.workspace.id, "provisioned workspace");
            Ok(account)
        }
        CreateOutcome::AlreadyExists => accounts
            .find(&user.id)
            .await?
            .ok_or_else(|| StorageError("account vanished after create race".to_owned()).into()),
    }
}
