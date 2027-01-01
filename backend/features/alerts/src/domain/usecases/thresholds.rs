//! Alert Thresholds: read the effective values of a Workspace, set admin
//! defaults (operator, audited) and Workspace overrides (owner). Values
//! are checked against the registry entry, and the Budget percentages
//! stay ordered (`warning <= exceeded`); see `entities::threshold`.

use std::collections::BTreeMap;

use shared_entities::budget::{EXCEEDED_PERCENT_KEY, WARNING_PERCENT_KEY};

use crate::domain::entities::playbook_content::Operator;
use crate::domain::entities::threshold::{
    REGISTRY, ThresholdError, ThresholdValue, Thresholds, find, resolve,
};
use crate::domain::repositories::{
    AdminThresholdChange, StoreError, StoredThreshold, ThresholdRepository,
};

/// Longest operator reason (characters).
pub const MAX_REASON_CHARS: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum SetError {
    #[error(transparent)]
    Threshold(#[from] ThresholdError),
    #[error("reason required")]
    ReasonRequired,
    #[error("reason too long")]
    ReasonTooLong,
    #[error(transparent)]
    Store(#[from] StoreError),
}

fn by_key(rows: &[StoredThreshold]) -> BTreeMap<String, ThresholdValue> {
    rows.iter()
        .map(|r| (r.key.clone(), r.value.clone()))
        .collect()
}

/// Is the resolved Budget pair still ordered (`warning <= exceeded`)? The
/// warning threshold must fire no later than the exceeded one, so a change
/// that would break the pair is refused like any other invalid value. Both
/// set routes check the pair that would be in effect after the change; no
/// other rule pairs two keys.
fn budget_pair_ordered(t: &Thresholds) -> bool {
    t.int(WARNING_PERCENT_KEY) <= t.int(EXCEEDED_PERCENT_KEY)
}

/// One of the two Budget percentage keys?
fn is_budget_percent(key: &str) -> bool {
    key == WARNING_PERCENT_KEY || key == EXCEEDED_PERCENT_KEY
}

/// Effective values for a Workspace (two partition reads).
pub async fn effective_thresholds(
    repo: &dyn ThresholdRepository,
    workspace_id: &str,
) -> Result<Thresholds, StoreError> {
    let admin = repo.admin_defaults().await?;
    let ws = repo.workspace_overrides(workspace_id).await?;
    Ok(resolve(REGISTRY, &by_key(&admin), &by_key(&ws)))
}

/// The admin view: defaults in effect (no Workspace) and the stored admin
/// rows (who, when, why).
pub async fn admin_thresholds(
    repo: &dyn ThresholdRepository,
) -> Result<(Thresholds, Vec<StoredThreshold>), StoreError> {
    let admin = repo.admin_defaults().await?;
    Ok((resolve(REGISTRY, &by_key(&admin), &BTreeMap::new()), admin))
}

/// Trimmed reason; required, at most [`MAX_REASON_CHARS`].
pub fn check_reason(reason: Option<&str>) -> Result<String, SetError> {
    let r = reason.map(str::trim).unwrap_or_default();
    if r.is_empty() {
        return Err(SetError::ReasonRequired);
    }
    if r.chars().count() > MAX_REASON_CHARS {
        return Err(SetError::ReasonTooLong);
    }
    Ok(r.to_owned())
}

/// Sets (`Some`) or clears the admin default of `key`, audited. Clearing a
/// default that is not set changes nothing (no audit entry).
pub async fn set_admin_threshold(
    repo: &dyn ThresholdRepository,
    key: &str,
    value: Option<ThresholdValue>,
    operator: &Operator,
    reason: Option<&str>,
    now: i64,
) -> Result<(), SetError> {
    let def = find(REGISTRY, key).ok_or(ThresholdError::NotFound)?;
    let value = value.map(|v| def.check(&v)).transpose()?;
    let reason = check_reason(reason)?;
    let rows = repo.admin_defaults().await?;
    let mut admin = by_key(&rows);
    if let Some(v) = value.as_ref() {
        admin.insert(key.to_owned(), v.clone());
    } else {
        admin.remove(key);
    }
    if is_budget_percent(key) && !budget_pair_ordered(&resolve(REGISTRY, &admin, &BTreeMap::new()))
    {
        return Err(ThresholdError::InvalidValue.into());
    }
    let before = rows.into_iter().find(|r| r.key == key).map(|r| r.value);
    if before.is_none() && value.is_none() {
        return Ok(());
    }
    let change = AdminThresholdChange {
        key: key.to_owned(),
        before,
        after: value.map(|value| StoredThreshold {
            key: key.to_owned(),
            value,
            updated_at: now,
            updated_by: operator.clone(),
            reason: Some(reason.clone()),
        }),
        operator: operator.clone(),
        reason: Some(reason),
        at: now,
    };
    repo.set_admin_default(&change).await?;
    Ok(())
}

/// Sets (`Some`) or clears the Workspace override of `key`. Only the
/// owner calls it (checked by the caller).
pub async fn set_workspace_threshold(
    repo: &dyn ThresholdRepository,
    workspace_id: &str,
    key: &str,
    value: Option<ThresholdValue>,
    user: &Operator,
    now: i64,
) -> Result<(), SetError> {
    let def = find(REGISTRY, key).ok_or(ThresholdError::NotFound)?;
    let row = value
        .map(|v| def.check(&v))
        .transpose()?
        .map(|value| StoredThreshold {
            key: key.to_owned(),
            value,
            updated_at: now,
            updated_by: user.clone(),
            reason: None,
        });
    let admin = by_key(&repo.admin_defaults().await?);
    let mut workspace = by_key(&repo.workspace_overrides(workspace_id).await?);
    if let Some(r) = row.as_ref() {
        workspace.insert(key.to_owned(), r.value.clone());
    } else {
        workspace.remove(key);
    }
    if is_budget_percent(key) && !budget_pair_ordered(&resolve(REGISTRY, &admin, &workspace)) {
        return Err(ThresholdError::InvalidValue.into());
    }
    repo.set_workspace_override(workspace_id, key, row.as_ref())
        .await?;
    Ok(())
}
