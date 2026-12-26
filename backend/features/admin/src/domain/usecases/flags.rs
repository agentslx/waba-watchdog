//! Feature flags: list, and set/clear a value with an audit entry.

use serde_json::{Value, json};

use crate::domain::entities::ops::{AuditItem, FlagView, Operator, group_flags};
use crate::domain::repositories::{AuditRepository, FlagRepository, OpsError};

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

/// Sets the value, then audits it (`flag.set` / `flag.cleared`). Clearing
/// a value that is not set changes nothing and is not audited.
pub async fn set_flag(
    flags: &dyn FlagRepository,
    audit: &dyn AuditRepository,
    input: SetFlag<'_>,
    operator: &Operator,
    now: i64,
) -> Result<FlagView, OpsError> {
    let before = flags
        .set(
            input.name,
            input.workspace_id,
            input.enabled,
            now,
            &operator.id,
        )
        .await?;
    if before.is_some() || input.enabled.is_some() {
        let as_json = |v: Option<bool>| v.map(Value::Bool).unwrap_or(Value::Null);
        audit
            .record(AuditItem {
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
                after: input.enabled.map(|b| json!(b)).unwrap_or(Value::Null),
                reason: input
                    .reason
                    .map(|r| r.trim().to_owned())
                    .filter(|r| !r.is_empty()),
            })
            .await?;
    }
    flag_view(flags, input.name).await
}
