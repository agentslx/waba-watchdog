//! Feature flags: list, and set/clear a value with an audit entry.

use serde_json::Value;

use crate::domain::entities::ops::{AuditItem, FlagView, Operator, group_flags};
use crate::domain::repositories::{FlagChange, FlagRepository, OpsError};

pub async fn list_flags(flags: &dyn FlagRepository) -> Result<Vec<FlagView>, OpsError> {
    Ok(group_flags(flags.list().await?))
}

/// The view of one flag (empty when nothing is set).
pub async fn flag_view(flags: &dyn FlagRepository, name: &str) -> Result<FlagView, OpsError> {
    Ok(list_flags(flags)
        .await?
        .into_iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| FlagView {
            name: name.to_owned(),
            global: None,
            workspaces: Vec::new(),
        }))
}

pub struct SetFlag<'a> {
    pub name: &'a str,
    pub workspace_id: Option<&'a str>,
    /// `None`: clear the value.
    pub enabled: Option<bool>,
    pub reason: Option<String>,
}

/// Sets the value and audits it (`flag.set` / `flag.cleared`) in one
/// all-or-nothing write. Clearing a value that is not set changes nothing
/// and is not audited.
pub async fn set_flag(
    flags: &dyn FlagRepository,
    input: SetFlag<'_>,
    operator: &Operator,
    now: i64,
) -> Result<FlagView, OpsError> {
    let change = FlagChange {
        name: input.name,
        workspace_id: input.workspace_id,
        enabled: input.enabled,
        now,
        by: &operator.id,
    };
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    let as_json = |v: Option<bool>| v.map(Value::Bool).unwrap_or(Value::Null);
    let audit = |before: Option<bool>| {
        if before.is_none() && input.enabled.is_none() {
            return None;
        }
        Some(AuditItem {
            id: String::new(), // assigned by the log
            at: now,
            actor: operator.clone(),
            action: if input.enabled.is_some() {
                "flag.set"
            } else {
                "flag.cleared"
            }
            .to_owned(),
            target: format!("flag.{}", input.name),
            workspace_id: input.workspace_id.map(str::to_owned),
            before: as_json(before),
            after: as_json(input.enabled),
            reason: reason.clone(),
        })
    };
    flags.set_audited(&change, &audit).await?;
    flag_view(flags, input.name).await
}
