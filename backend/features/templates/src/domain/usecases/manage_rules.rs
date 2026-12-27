//! Operator edits of Lint rules (admin portal). Every change is audited.

use crate::domain::entities::lint::{LintLanguage, LintRule, RuleKind, Severity, Signal};
use crate::domain::repositories::{LintRuleRepository, RuleChange, StoreError};

pub const MAX_ID: usize = 48;
pub const MAX_TERMS: usize = 200;
pub const MAX_TERM: usize = 200;
pub const MAX_REWRITE: usize = 500;
pub const MAX_NOTE: usize = 500;
pub const MAX_REASON: usize = 500;
pub const MAX_THRESHOLD: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("invalid rule id")]
    InvalidId,
    #[error("invalid terms")]
    InvalidTerms,
    #[error("a pattern does not compile or matches empty text")]
    InvalidPattern,
    #[error("invalid rewrite")]
    InvalidRewrite,
    #[error("invalid note or reason")]
    InvalidNote,
    #[error("invalid threshold")]
    InvalidThreshold,
    #[error("no such rule")]
    NotFound,
    #[error("changed concurrently")]
    Conflict,
    #[error("storage error")]
    Storage,
}

/// What the operator sends for one rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleInput {
    pub kind: RuleKind,
    pub signal: Signal,
    pub severity: Severity,
    pub enabled: bool,
    pub terms: Vec<String>,
    pub threshold: u32,
    pub rewrite: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operator {
    pub id: String,
    pub email: String,
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= MAX_ID
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Checks a rule before it is stored: id slug, terms per kind (patterns
/// must compile and never match empty text), text lengths, threshold.
pub fn validate_rule(rule: &LintRule) -> Result<(), RuleError> {
    if !valid_id(&rule.id) {
        return Err(RuleError::InvalidId);
    }
    if rule.terms.len() > MAX_TERMS
        || rule
            .terms
            .iter()
            .any(|t| t.trim().is_empty() || t.chars().count() > MAX_TERM)
        || (rule.kind.needs_terms() && rule.terms.is_empty())
    {
        return Err(RuleError::InvalidTerms);
    }
    if rule.kind == RuleKind::Pattern {
        for t in &rule.terms {
            match regex_lite::RegexBuilder::new(t)
                .case_insensitive(true)
                .build()
            {
                Ok(re) if !re.is_match("") => {}
                _ => return Err(RuleError::InvalidPattern),
            }
        }
    }
    let rewrite = rule.rewrite.trim();
    if rewrite.is_empty() || rewrite.chars().count() > MAX_REWRITE {
        return Err(RuleError::InvalidRewrite);
    }
    if rule
        .note
        .as_deref()
        .is_some_and(|n| n.chars().count() > MAX_NOTE)
    {
        return Err(RuleError::InvalidNote);
    }
    if rule.threshold > MAX_THRESHOLD {
        return Err(RuleError::InvalidThreshold);
    }
    Ok(())
}

fn store(e: StoreError) -> RuleError {
    match e {
        StoreError::Conflict => RuleError::Conflict,
        StoreError::Storage(e) => {
            tracing::error!(error = %e, "lint rule storage failed");
            RuleError::Storage
        }
    }
}

fn clean_reason(reason: Option<String>) -> Result<Option<String>, RuleError> {
    let reason = reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    if reason
        .as_deref()
        .is_some_and(|r| r.chars().count() > MAX_REASON)
    {
        return Err(RuleError::InvalidNote);
    }
    Ok(reason)
}

pub async fn list_rules(
    repo: &dyn LintRuleRepository,
    language: LintLanguage,
) -> Result<Vec<LintRule>, RuleError> {
    repo.rules(language).await.map_err(store)
}

/// Creates or replaces rule `id` of `language`.
pub async fn save_rule(
    repo: &dyn LintRuleRepository,
    language: LintLanguage,
    id: &str,
    input: RuleInput,
    operator: &Operator,
    reason: Option<String>,
    now: i64,
) -> Result<LintRule, RuleError> {
    let note = input
        .note
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    let rule = LintRule {
        id: id.to_owned(),
        language,
        kind: input.kind,
        signal: input.signal,
        severity: input.severity,
        enabled: input.enabled,
        terms: input.terms.iter().map(|t| t.trim().to_owned()).collect(),
        threshold: input.threshold,
        rewrite: input.rewrite.trim().to_owned(),
        note,
        updated_at: now,
        updated_by: Some(operator.email.clone()),
    };
    validate_rule(&rule)?;
    let reason = clean_reason(reason)?;
    let before = repo
        .rules(language)
        .await
        .map_err(store)?
        .into_iter()
        .find(|r| r.id == id);
    let change = RuleChange {
        before,
        by_id: operator.id.clone(),
        by_email: operator.email.clone(),
        reason,
        now,
    };
    repo.save(&rule, &change).await.map_err(store)?;
    Ok(rule)
}

pub async fn delete_rule(
    repo: &dyn LintRuleRepository,
    language: LintLanguage,
    id: &str,
    operator: &Operator,
    reason: Option<String>,
    now: i64,
) -> Result<(), RuleError> {
    let reason = clean_reason(reason)?;
    let before = repo
        .rules(language)
        .await
        .map_err(store)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or(RuleError::NotFound)?;
    let change = RuleChange {
        before: Some(before),
        by_id: operator.id.clone(),
        by_email: operator.email.clone(),
        reason,
        now,
    };
    repo.delete(&change).await.map_err(store)
}
