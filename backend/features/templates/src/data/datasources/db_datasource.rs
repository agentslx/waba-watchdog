//! Tables of the `templates` feature (tables API, ADR-0002).
//!
//! - `lint_rule`: one item per rule, key `<language>` / `<rule id>`; all
//!   rules of a language are one partition query.
//! - `lint_rule_seed`: one item per language once its default rules were
//!   seeded, so deleted rules stay deleted.
//! - `lint_usage`: Lints per Workspace and month, key `<workspace id>` /
//!   `<YYYY-MM>`, atomic add; expires about a year after the month.
//! - `ai_lint_usage`: AI Lints per Workspace and month, same shape.
//! - `lint_review`: AI Lint review jobs, key `<workspace id>` / `<review
//!   id>`; the draft only until the review finished; expire after 7 days.
//! - `templates_entitlements`: local copy of billing's Entitlements per
//!   Workspace (`entitlements.changed`, latest `changed_at` wins).

use infra_db::{Entity, Key};
use serde::{Deserialize, Serialize};
use shared_entities::entitlements::Entitlements;

use crate::domain::entities::lint::LintRule;
use crate::domain::entities::review::LintReview;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintRuleRow {
    /// App tag of the language (`es-419`).
    pub language: String,
    pub id: String,
    pub rule: LintRule,
}

impl Entity for LintRuleRow {
    const TABLE: &'static str = "lint_rule";
    fn key(&self) -> Key {
        Key::new(&self.language, &self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintRuleSeedRow {
    pub language: String,
    pub seeded_at: i64,
}

impl Entity for LintRuleSeedRow {
    const TABLE: &'static str = "lint_rule_seed";
    fn key(&self) -> Key {
        Key::single(&self.language)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintUsageRow {
    pub workspace_id: String,
    /// `YYYY-MM` (UTC).
    pub period: String,
    pub lints: i64,
    /// Unix seconds (TTL).
    pub expires_at: i64,
}

impl Entity for LintUsageRow {
    const TABLE: &'static str = "lint_usage";
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.period)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// AI Lints per Workspace and month (same shape as `lint_usage`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiLintUsageRow {
    pub workspace_id: String,
    /// `YYYY-MM` (UTC).
    pub period: String,
    pub lints: i64,
    /// Unix seconds (TTL).
    pub expires_at: i64,
}

impl Entity for AiLintUsageRow {
    const TABLE: &'static str = "ai_lint_usage";
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.period)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintReviewRow {
    pub workspace_id: String,
    pub id: String,
    pub review: LintReview,
    /// Unix seconds (TTL).
    pub expires_at: i64,
}

impl Entity for LintReviewRow {
    const TABLE: &'static str = "lint_review";
    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.id)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitlementsCopyRow {
    pub workspace_id: String,
    pub entitlements: Entitlements,
    pub changed_at: i64,
}

impl Entity for EntitlementsCopyRow {
    const TABLE: &'static str = "templates_entitlements";
    fn key(&self) -> Key {
        Key::single(&self.workspace_id)
    }
}
