//! Feature flags: list the catalog with its stored overrides, and set or
//! clear an override with an audit entry. Only catalog flags can be set.

use serde_json::Value;
use shared_entities::flags::{FlagDef, FlagScope, Lookup, valid_name};

use crate::domain::entities::ops::{AuditItem, FlagView, Operator, catalog_views};
use crate::domain::repositories::{FlagChange, FlagRepository, OpsError};

pub async fn list_flags(
    flags: &dyn FlagRepository,
    catalog: &[FlagDef],
) -> Result<Vec<FlagView>, OpsError> {
    Ok(catalog_views(catalog, flags.list().await?))
}

/// Longest reason kept in the audit log (same as Plan overrides).
pub const MAX_REASON_CHARS: usize = 500;

pub struct SetFlag<'a> {
    pub name: &'a str,
    pub workspace_id: Option<&'a str>,
    /// `None`: clear the value.
    pub enabled: Option<bool>,
    pub reason: Option<String>,
}

/// Sets the value and audits it (`flag.set` / `flag.cleared`) in one
/// all-or-nothing write. Clearing a value that is not set changes nothing
/// and is not audited. `InvalidFlag`: bad name shape, or a Workspace value
/// for a global-only flag; `UnknownFlag`: not in the catalog;
/// `ReasonRequired` / `ReasonTooLong` (> [`MAX_REASON_CHARS`]).
pub async fn set_flag(
    flags: &dyn FlagRepository,
    catalog: &[FlagDef],
    input: SetFlag<'_>,
    operator: &Operator,
    now: i64,
) -> Result<FlagView, OpsError> {
    if !valid_name(input.name) {
        return Err(OpsError::InvalidFlag);
    }
    let def = match Lookup::of(catalog, input.name) {
        Lookup::Known(def) => def,
        Lookup::Unknown => return Err(OpsError::UnknownFlag),
    };
    if def.scope == FlagScope::Global && input.workspace_id.is_some() {
        return Err(OpsError::InvalidFlag);
    }
    let Some(reason) = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_owned)
    else {
        return Err(OpsError::ReasonRequired);
    };
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(OpsError::ReasonTooLong);
    }
    let change = FlagChange {
        name: input.name,
        workspace_id: input.workspace_id,
        enabled: input.enabled,
        now,
        by: &operator.id,
    };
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
            reason: Some(reason.clone()),
        })
    };
    flags.set_audited(&change, &audit).await?;
    let views = list_flags(flags, catalog).await?;
    views
        .into_iter()
        .find(|v| v.def.name == def.name)
        .ok_or(OpsError::UnknownFlag)
}
