//! `DirectoryRepository` over the `workspace` feature's read model
//! (`workspace::directory`), which owns the tables and their indexes, plus
//! admin's own Plan copy (`plan_copy`).

use async_trait::async_trait;
use futures::{StreamExt, TryStreamExt, stream};
use infra_db::Db;
use shared_entities::entitlements::PlanId;
use workspace::directory::{
    Directory, DirectoryError as WsError, DirectoryPage, MemberEntry, UserEntry, WorkspaceEntry,
};

use crate::data::plan_copy::DbPlanCopies;
use crate::domain::entities::directory::{
    Membership, Onboarding, Owner, Page, PageRequest, UserSummary, WorkspaceSummary,
};
use crate::domain::repositories::{DirectoryError, DirectoryRepository};

/// Plan copy lookups of one page run this many at a time (order kept).
const LOOKUP_CONCURRENCY: usize = 10;

pub struct WorkspaceDirectory {
    directory: Directory,
    plans: DbPlanCopies,
}

impl WorkspaceDirectory {
    pub fn new(db: Db) -> Self {
        Self {
            directory: Directory::new(db.clone()),
            plans: DbPlanCopies::new(db),
        }
    }

    /// `summary` with its Plan copy (Free when none arrived yet).
    async fn with_plan(
        &self,
        mut summary: WorkspaceSummary,
    ) -> Result<WorkspaceSummary, DirectoryError> {
        if let Some(copy) = self.plans.get(&summary.id).await? {
            summary.plan = copy.plan;
            summary.trial_ends_at = copy.trial_ends_at;
        }
        Ok(summary)
    }
}

fn err(e: WsError) -> DirectoryError {
    match e {
        WsError::InvalidCursor => DirectoryError::InvalidCursor,
        WsError::Storage(s) => DirectoryError::Storage(s),
    }
}

fn page<A, B>(p: DirectoryPage<A>, f: impl Fn(A) -> B) -> Page<B> {
    Page {
        items: p.items.into_iter().map(f).collect(),
        next: p.next,
    }
}

fn workspace(w: WorkspaceEntry) -> WorkspaceSummary {
    WorkspaceSummary {
        id: w.id,
        owner: Owner {
            id: w.owner_id,
            email: w.owner_email,
        },
        onboarding: if w.onboarding_completed {
            Onboarding::Completed
        } else {
            Onboarding::Pending
        },
        timezone: w.timezone,
        currency: w.currency,
        created_at: w.created_at,
        plan: PlanId::Free,
        trial_ends_at: None,
    }
}

fn user(u: UserEntry) -> UserSummary {
    UserSummary {
        id: u.id,
        email: u.email,
        language: u.language,
        workspace_id: u.workspace_id,
        created_at: u.created_at,
    }
}

fn membership(m: MemberEntry) -> Membership {
    Membership {
        workspace_id: m.workspace_id,
        user_id: m.user_id,
        email: m.email,
        role: m.role,
        joined_at: m.joined_at,
    }
}

#[async_trait]
impl DirectoryRepository for WorkspaceDirectory {
    async fn workspaces(&self, p: &PageRequest) -> Result<Page<WorkspaceSummary>, DirectoryError> {
        let found = self
            .directory
            .workspaces(p.limit, p.cursor.as_deref())
            .await
            .map_err(err)?;
        let found = page(found, workspace);
        let items = stream::iter(found.items)
            .map(|w| self.with_plan(w))
            .buffered(LOOKUP_CONCURRENCY)
            .try_collect()
            .await?;
        Ok(Page {
            items,
            next: found.next,
        })
    }

    async fn workspace(&self, id: &str) -> Result<Option<WorkspaceSummary>, DirectoryError> {
        match self.directory.workspace(id).await.map_err(err)? {
            Some(w) => Ok(Some(self.with_plan(workspace(w)).await?)),
            None => Ok(None),
        }
    }

    async fn members(&self, workspace_id: &str) -> Result<Vec<Membership>, DirectoryError> {
        let found = self.directory.members(workspace_id).await.map_err(err)?;
        Ok(found.into_iter().map(membership).collect())
    }

    async fn users(
        &self,
        email_prefix: &str,
        p: &PageRequest,
    ) -> Result<Page<UserSummary>, DirectoryError> {
        let found = self
            .directory
            .users(email_prefix, p.limit, p.cursor.as_deref())
            .await
            .map_err(err)?;
        Ok(page(found, user))
    }

    async fn user(&self, id: &str) -> Result<Option<UserSummary>, DirectoryError> {
        Ok(self.directory.user(id).await.map_err(err)?.map(user))
    }

    async fn memberships(&self, user_id: &str) -> Result<Vec<Membership>, DirectoryError> {
        let found = self.directory.memberships(user_id).await.map_err(err)?;
        Ok(found.into_iter().map(membership).collect())
    }
}
