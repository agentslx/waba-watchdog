//! First login: give a verified, non-disposable user a Workspace with
//! themselves as owner Member. Idempotent, also under concurrent calls.

use shared_entities::User;
use shared_entities::workspace::WorkspaceCreated;

use crate::domain::entities::account::Account;
use crate::domain::entities::email_policy::{EmailVerdict, check_email};
use crate::domain::entities::workspace::WorkspaceSettings;
use crate::domain::repositories::{
    AccountRepository, CreateOutcome, StorageError, WorkspaceEvents,
};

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
    events: &dyn WorkspaceEvents,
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
            let created = WorkspaceCreated {
                workspace_id: account.workspace.id.as_str().to_owned(),
                owner_user_id: user.id.as_str().to_owned(),
                created_at: account.workspace.created_at,
            };
            // Best effort: `billing` also provisions lazily on first read,
            // so a lost event delays the trial record, never loses it.
            if let Err(e) = events.workspace_created(&created).await {
                tracing::error!(workspace_id = %created.workspace_id, error = %e, "workspace.created not published");
            }
            Ok(account)
        }
        CreateOutcome::AlreadyExists => accounts
            .find(&user.id)
            .await?
            .ok_or_else(|| StorageError("account vanished after create race".to_owned()).into()),
    }
}
