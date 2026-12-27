use async_trait::async_trait;
use shared_entities::entitlements::{Entitlements, EntitlementsChanged};

use crate::domain::entities::lint::{LintLanguage, LintRule};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Another writer changed the same item meanwhile.
    #[error("changed concurrently")]
    Conflict,
    #[error("storage error: {0}")]
    Storage(String),
}

/// Who changed a rule, for the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleChange {
    /// Value before (`None`: a new rule).
    pub before: Option<LintRule>,
    pub by_id: String,
    pub by_email: String,
    pub reason: Option<String>,
    pub now: i64,
}

/// Lint rules per language. A language never read before is seeded with
/// [`crate::domain::entities::default_rules::default_rules`] once; rules
/// the operator deletes stay deleted.
#[async_trait]
pub trait LintRuleRepository: Send + Sync {
    /// Every rule of `language` (enabled or not), by id.
    async fn rules(&self, language: LintLanguage) -> Result<Vec<LintRule>, StoreError>;
    /// Creates or replaces the rule and writes the audit entry, all-or-nothing.
    /// `Conflict` when the stored rule is no longer `change.before`.
    async fn save(&self, rule: &LintRule, change: &RuleChange) -> Result<(), StoreError>;
    /// Deletes `change.before` and writes the audit entry, all-or-nothing.
    async fn delete(&self, change: &RuleChange) -> Result<(), StoreError>;
}

/// Lints run per Workspace and month.
#[async_trait]
pub trait LintUsageRepository: Send + Sync {
    async fn used(&self, workspace_id: &str, period: &str) -> Result<u64, StoreError>;
    /// Atomic add; returns the count after it. `expires_at`: retention of
    /// the counter (Unix seconds).
    async fn add(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        expires_at: i64,
    ) -> Result<u64, StoreError>;
}

/// Local copy of billing's Entitlements (`entitlements.changed`).
#[async_trait]
pub trait EntitlementsRepository: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Result<Option<Entitlements>, StoreError>;
    /// Keeps the snapshot with the latest `changed_at`.
    async fn record(&self, change: &EntitlementsChanged) -> Result<(), StoreError>;
}

/// The caller's Workspace (owned by the `workspace` feature).
#[async_trait]
pub trait WorkspaceLookup: Send + Sync {
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError>;
}
