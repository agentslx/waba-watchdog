//! Repository impls over the tables API (`datasources::db_datasource`),
//! the shared audit log and the `workspace` read model.

use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_db::{Db, Entity, Error as DbError, Key, Query, Transaction};
use shared_entities::entitlements::{Entitlements, EntitlementsChanged};
use workspace::directory::Directory;

use crate::data::datasources::db_datasource::{
    AiLintUsageRow, EntitlementsCopyRow, LintReviewRow, LintRuleRow, LintRuleSeedRow, LintUsageRow,
};
use crate::domain::entities::default_rules::default_rules;
use crate::domain::entities::lint::{LintLanguage, LintRule};
use crate::domain::entities::review::{LintReview, ReviewStatus};
use crate::domain::repositories::{
    EntitlementsRepository, LintReviewRepository, LintRuleRepository, LintUsageRepository,
    RuleChange, StoreError, WorkspaceLookup,
};
use crate::domain::usecases::ai_review::review_expires_at;

/// Most rules one language holds (one partition query).
const MAX_RULES: usize = 500;
/// Retries when another delivery wrote the same item first.
const VERSION_RETRIES: usize = 3;

fn storage(e: impl std::fmt::Display) -> StoreError {
    StoreError::Storage(e.to_string())
}

fn written(e: DbError) -> StoreError {
    match e {
        DbError::ConditionFailed => StoreError::Conflict,
        e => storage(e),
    }
}

fn rule_row(rule: &LintRule) -> LintRuleRow {
    LintRuleRow {
        language: rule.language.as_str().to_owned(),
        id: rule.id.clone(),
        rule: rule.clone(),
    }
}

fn rule_json(rule: Option<&LintRule>) -> serde_json::Value {
    rule.and_then(|r| serde_json::to_value(r).ok())
        .unwrap_or(serde_json::Value::Null)
}

#[derive(Clone)]
pub struct DbLintRules {
    db: Db,
    audit: AuditLog,
}

impl DbLintRules {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }

    /// Seeds the default rules of a language once (first reader wins).
    async fn ensure_seeded(&self, language: LintLanguage) -> Result<(), StoreError> {
        let tag = language.as_str();
        let seeds = self.db.table::<LintRuleSeedRow>();
        if seeds
            .get(&Key::single(tag))
            .await
            .map_err(storage)?
            .is_some()
        {
            return Ok(());
        }
        let marker = LintRuleSeedRow {
            language: tag.to_owned(),
            seeded_at: 0,
        };
        let tx = default_rules(language)
            .iter()
            .fold(Transaction::new().put_if_absent(&marker), |tx, r| {
                tx.put_if_absent(&rule_row(r))
            });
        match self.db.transact(tx).await {
            // Another reader seeded meanwhile.
            Ok(()) | Err(DbError::ConditionFailed) => Ok(()),
            Err(e) => Err(storage(e)),
        }
    }

    fn entry(&self, action: &str, rule: &LintRule, change: &RuleChange) -> AuditEntry {
        AuditEntry::new(
            change.now,
            Actor::new(&change.by_id, &change.by_email),
            action,
            &format!("lint_rule.{}.{}", rule.language.as_str(), rule.id),
        )
        .reason(change.reason.clone())
    }
}

#[async_trait]
impl LintRuleRepository for DbLintRules {
    async fn rules(&self, language: LintLanguage) -> Result<Vec<LintRule>, StoreError> {
        self.ensure_seeded(language).await?;
        let page = self
            .db
            .table::<LintRuleRow>()
            .query(Query::partition(language.as_str()).limit(MAX_RULES))
            .await
            .map_err(storage)?;
        Ok(page.items.into_iter().map(|r| r.rule).collect())
    }

    async fn save(&self, rule: &LintRule, change: &RuleChange) -> Result<(), StoreError> {
        self.ensure_seeded(rule.language).await?;
        let row = rule_row(rule);
        let current = self
            .db
            .table::<LintRuleRow>()
            .get_versioned(&row.key())
            .await
            .map_err(storage)?;
        let tx = match (&current, &change.before) {
            (None, None) => Transaction::new().put_if_absent(&row),
            (Some(c), Some(before)) if c.item.rule == *before => {
                Transaction::new().put_if_version(&row, &c.version)
            }
            _ => return Err(StoreError::Conflict),
        };
        let entry = self
            .entry("lint_rule.set", rule, change)
            .change(rule_json(change.before.as_ref()), rule_json(Some(rule)));
        self.db
            .transact(self.audit.stage(tx, &entry))
            .await
            .map_err(written)
    }

    async fn delete(&self, change: &RuleChange) -> Result<(), StoreError> {
        let Some(before) = &change.before else {
            return Err(StoreError::Conflict);
        };
        let row = rule_row(before);
        let current = self
            .db
            .table::<LintRuleRow>()
            .get(&row.key())
            .await
            .map_err(storage)?;
        if current.map(|c| c.rule).as_ref() != Some(before) {
            return Err(StoreError::Conflict);
        }
        let entry = self
            .entry("lint_rule.delete", before, change)
            .change(rule_json(Some(before)), serde_json::Value::Null);
        let tx = Transaction::new().delete::<LintRuleRow>(&row.key());
        self.db
            .transact(self.audit.stage(tx, &entry))
            .await
            .map_err(written)
    }
}

#[derive(Clone)]
pub struct DbLintUsage {
    db: Db,
}

impl DbLintUsage {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl LintUsageRepository for DbLintUsage {
    async fn used(&self, workspace_id: &str, period: &str) -> Result<u64, StoreError> {
        let row = self
            .db
            .table::<LintUsageRow>()
            .get(&Key::new(workspace_id, period))
            .await
            .map_err(storage)?;
        Ok(row.map_or(0, |r| r.lints.max(0) as u64))
    }

    async fn add(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        expires_at: i64,
    ) -> Result<u64, StoreError> {
        let seed = LintUsageRow {
            workspace_id: workspace_id.to_owned(),
            period: period.to_owned(),
            lints: 0,
            expires_at,
        };
        let row = self
            .db
            .table::<LintUsageRow>()
            .add(&seed, "lints", delta)
            .await
            .map_err(storage)?;
        Ok(row.lints.max(0) as u64)
    }
}

/// AI Lints per Workspace and month (`ai_lint_usage`).
#[derive(Clone)]
pub struct DbAiLintUsage {
    db: Db,
}

impl DbAiLintUsage {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl LintUsageRepository for DbAiLintUsage {
    async fn used(&self, workspace_id: &str, period: &str) -> Result<u64, StoreError> {
        let row = self
            .db
            .table::<AiLintUsageRow>()
            .get(&Key::new(workspace_id, period))
            .await
            .map_err(storage)?;
        Ok(row.map_or(0, |r| r.lints.max(0) as u64))
    }

    async fn add(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        expires_at: i64,
    ) -> Result<u64, StoreError> {
        let seed = AiLintUsageRow {
            workspace_id: workspace_id.to_owned(),
            period: period.to_owned(),
            lints: 0,
            expires_at,
        };
        let row = self
            .db
            .table::<AiLintUsageRow>()
            .add(&seed, "lints", delta)
            .await
            .map_err(storage)?;
        Ok(row.lints.max(0) as u64)
    }
}

/// AI Lint review jobs (`lint_review`).
#[derive(Clone)]
pub struct DbLintReviews {
    db: Db,
}

impl DbLintReviews {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn review_row(review: &LintReview) -> LintReviewRow {
    LintReviewRow {
        workspace_id: review.workspace_id.clone(),
        id: review.id.clone(),
        review: review.clone(),
        expires_at: review_expires_at(review),
    }
}

#[async_trait]
impl LintReviewRepository for DbLintReviews {
    async fn create(&self, review: &LintReview) -> Result<(), StoreError> {
        self.db
            .table::<LintReviewRow>()
            .put_if_absent(&review_row(review))
            .await
            .map(|_| ())
            .map_err(written)
    }

    async fn get(&self, workspace_id: &str, id: &str) -> Result<Option<LintReview>, StoreError> {
        Ok(self
            .db
            .table::<LintReviewRow>()
            .get(&Key::new(workspace_id, id))
            .await
            .map_err(storage)?
            .map(|r| r.review))
    }

    async fn replace(&self, review: &LintReview, from: ReviewStatus) -> Result<(), StoreError> {
        let table = self.db.table::<LintReviewRow>();
        let row = review_row(review);
        let Some(current) = table.get_versioned(&row.key()).await.map_err(storage)? else {
            return Err(StoreError::Conflict);
        };
        if current.item.review.status != from {
            return Err(StoreError::Conflict);
        }
        table
            .put_if_version(&row, &current.version)
            .await
            .map(|_| ())
            .map_err(written)
    }
}

#[derive(Clone)]
pub struct DbEntitlements {
    db: Db,
}

impl DbEntitlements {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl EntitlementsRepository for DbEntitlements {
    async fn get(&self, workspace_id: &str) -> Result<Option<Entitlements>, StoreError> {
        Ok(self
            .db
            .table::<EntitlementsCopyRow>()
            .get(&Key::single(workspace_id))
            .await
            .map_err(storage)?
            .map(|r| r.entitlements))
    }

    async fn record(&self, change: &EntitlementsChanged) -> Result<(), StoreError> {
        let table = self.db.table::<EntitlementsCopyRow>();
        let row = EntitlementsCopyRow {
            workspace_id: change.workspace_id.clone(),
            entitlements: change.entitlements.clone(),
            changed_at: change.changed_at,
        };
        for _ in 0..VERSION_RETRIES {
            let written = match table.get_versioned(&row.key()).await.map_err(storage)? {
                Some(current) if current.item.changed_at > row.changed_at => return Ok(()),
                Some(current) => table.put_if_version(&row, &current.version).await,
                None => table.put_if_absent(&row).await,
            };
            match written {
                Ok(_) => return Ok(()),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StoreError::Conflict)
    }
}

/// The caller's Workspace from the `workspace` read model (Members by user).
#[derive(Clone)]
pub struct DirectoryLookup {
    directory: Directory,
}

impl DirectoryLookup {
    pub fn new(db: Db) -> Self {
        Self {
            directory: Directory::new(db),
        }
    }
}

#[async_trait]
impl WorkspaceLookup for DirectoryLookup {
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError> {
        let members = self.directory.memberships(user_id).await.map_err(storage)?;
        Ok(members.into_iter().next().map(|m| m.workspace_id))
    }

    async fn membership(&self, user_id: &str) -> Result<Option<(String, bool)>, StoreError> {
        let members = self.directory.memberships(user_id).await.map_err(storage)?;
        Ok(members
            .into_iter()
            .next()
            .map(|m| (m.workspace_id, m.role == "owner")))
    }

    async fn workspace_currency(&self, workspace_id: &str) -> Result<Option<String>, StoreError> {
        let workspace = self
            .directory
            .workspace(workspace_id)
            .await
            .map_err(storage)?;
        Ok(workspace.map(|w| w.currency))
    }
}
