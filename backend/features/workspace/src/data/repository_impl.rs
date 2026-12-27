use async_trait::async_trait;
use infra_db::{Db, Entity, Error as DbError, Key, Transaction};
use shared_entities::{User, UserId};

use crate::data::datasources::db_datasource::{
    MemberRow, UserProfileRow, WorkspaceRow, member_key, user_key, workspace_key,
};
use crate::domain::entities::member::{Member, MemberRole};
use crate::domain::entities::profile::{Language, Profile, UserProfile};
use crate::domain::entities::workspace::{
    Currency, CurrencySource, SettingsPatch, Timezone, Workspace, WorkspaceId, WorkspaceSettings,
};
use crate::domain::repositories::{CreateOutcome, ProfileRepository, StorageError};

/// Retries of a read-modify-write when another write won the race.
const VERSION_RETRIES: usize = 3;

pub struct DbProfileRepository {
    db: Db,
}

impl DbProfileRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Read-modify-write of one item with optimistic concurrency. `change`
    /// runs on the fresh item on every try. Returns the item as written.
    async fn update<T: Entity + Clone>(
        &self,
        key: &Key,
        change: impl Fn(&mut T) -> Result<(), StorageError>,
    ) -> Result<T, StorageError> {
        let table = self.db.table::<T>();
        for _ in 0..VERSION_RETRIES {
            let current = table
                .get_versioned(key)
                .await
                .map_err(storage)?
                .ok_or_else(|| StorageError(format!("{} item missing", T::TABLE)))?;
            let mut item = current.item.clone();
            change(&mut item)?;
            match table.put_if_version(&item, &current.version).await {
                Ok(_) => return Ok(item),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StorageError(format!(
            "{} update kept conflicting",
            T::TABLE
        )))
    }
}

fn storage(e: DbError) -> StorageError {
    StorageError(e.to_string())
}

fn corrupt(what: &str) -> StorageError {
    StorageError(format!("stored {what} is invalid"))
}

fn source_str(s: CurrencySource) -> &'static str {
    match s {
        CurrencySource::Default => "default",
        CurrencySource::Suggested => "suggested",
        CurrencySource::User => "user",
    }
}

fn parse_source(s: &str) -> Option<CurrencySource> {
    match s {
        "default" => Some(CurrencySource::Default),
        "suggested" => Some(CurrencySource::Suggested),
        "user" => Some(CurrencySource::User),
        _ => None,
    }
}

fn to_settings(row: &WorkspaceRow) -> Result<WorkspaceSettings, StorageError> {
    Ok(WorkspaceSettings {
        timezone: Timezone::parse(&row.timezone).ok_or_else(|| corrupt("timezone"))?,
        currency: Currency::parse(&row.currency).ok_or_else(|| corrupt("currency"))?,
        currency_source: parse_source(&row.currency_source)
            .ok_or_else(|| corrupt("currency source"))?,
        onboarding_completed: row.onboarding_completed,
    })
}

fn write_settings(row: &mut WorkspaceRow, settings: &WorkspaceSettings) {
    row.timezone = settings.timezone.as_str().to_owned();
    row.currency = settings.currency.as_str().to_owned();
    row.currency_source = source_str(settings.currency_source).to_owned();
    row.onboarding_completed = settings.onboarding_completed;
}

fn to_profile(
    profile: UserProfileRow,
    workspace: WorkspaceRow,
    member: MemberRow,
) -> Result<Profile, StorageError> {
    let workspace_id = WorkspaceId::new(workspace.workspace_id.clone());
    let language = match profile.language.as_deref() {
        Some(tag) => Some(Language::from_tag(tag).ok_or_else(|| corrupt("language"))?),
        None => None,
    };
    let settings = to_settings(&workspace)?;
    Ok(Profile {
        user: UserProfile {
            user_id: UserId::new(profile.user_id.clone()),
            email: profile.email,
            language,
            workspace_id: workspace_id.clone(),
            created_at: profile.created_at,
        },
        member: Member {
            workspace_id: workspace_id.clone(),
            user_id: UserId::new(member.user_id),
            role: MemberRole::parse(&member.role).ok_or_else(|| corrupt("member role"))?,
            joined_at: member.joined_at,
        },
        workspace: Workspace {
            id: workspace_id,
            settings,
            created_at: workspace.created_at,
        },
    })
}

#[async_trait]
impl ProfileRepository for DbProfileRepository {
    async fn find(&self, user_id: &UserId) -> Result<Option<Profile>, StorageError> {
        let Some(profile) = self
            .db
            .table::<UserProfileRow>()
            .get(&user_key(user_id.as_str()))
            .await
            .map_err(storage)?
        else {
            return Ok(None);
        };
        let workspace = self
            .db
            .table::<WorkspaceRow>()
            .get(&workspace_key(&profile.workspace_id))
            .await
            .map_err(storage)?
            .ok_or_else(|| corrupt("workspace reference"))?;
        let member = self
            .db
            .table::<MemberRow>()
            .get(&member_key(&profile.workspace_id, &profile.user_id))
            .await
            .map_err(storage)?
            .ok_or_else(|| corrupt("member reference"))?;
        to_profile(profile, workspace, member).map(Some)
    }

    async fn create_with_owner_workspace(
        &self,
        user: &User,
        settings: WorkspaceSettings,
        now: i64,
    ) -> Result<CreateOutcome, StorageError> {
        let workspace_id = format!("ws_{}", uuid::Uuid::new_v4().simple());
        let profile = UserProfileRow {
            user_id: user.id.as_str().to_owned(),
            email: user.email.clone(),
            language: None,
            workspace_id: workspace_id.clone(),
            created_at: now,
        };
        let workspace = WorkspaceRow {
            workspace_id: workspace_id.clone(),
            timezone: settings.timezone.as_str().to_owned(),
            currency: settings.currency.as_str().to_owned(),
            currency_source: source_str(settings.currency_source).to_owned(),
            onboarding_completed: settings.onboarding_completed,
            created_by: user.id.as_str().to_owned(),
            created_at: now,
        };
        let member = MemberRow {
            workspace_id,
            user_id: user.id.as_str().to_owned(),
            role: MemberRole::Owner.as_str().to_owned(),
            joined_at: now,
        };
        // The profile is the per-user lock: a concurrent first call fails the
        // whole transaction, so no orphan Workspace is left behind.
        let tx = Transaction::new()
            .put_if_absent(&profile)
            .put_if_absent(&workspace)
            .put_if_absent(&member);
        match self.db.transact(tx).await {
            Ok(()) => {
                to_profile(profile, workspace, member).map(|a| CreateOutcome::Created(Box::new(a)))
            }
            Err(DbError::ConditionFailed) => Ok(CreateOutcome::AlreadyExists),
            Err(e) => Err(storage(e)),
        }
    }

    async fn update_settings(
        &self,
        workspace_id: &WorkspaceId,
        patch: &SettingsPatch,
    ) -> Result<WorkspaceSettings, StorageError> {
        let row = self
            .update::<WorkspaceRow>(&workspace_key(workspace_id.as_str()), |row| {
                let mut settings = to_settings(row)?;
                patch.apply(&mut settings);
                write_settings(row, &settings);
                Ok(())
            })
            .await?;
        to_settings(&row)
    }

    async fn save_language(
        &self,
        user_id: &UserId,
        language: Language,
    ) -> Result<(), StorageError> {
        self.update::<UserProfileRow>(&user_key(user_id.as_str()), |row| {
            row.language = Some(language.tag().to_owned());
            Ok(())
        })
        .await
        .map(|_| ())
    }
}
