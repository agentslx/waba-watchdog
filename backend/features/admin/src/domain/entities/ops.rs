//! Operator tools: feature flags, audit entries, system health counters.

use std::collections::BTreeMap;

use serde_json::Value;

/// The signed-in admin doing a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operator {
    pub id: String,
    pub email: String,
}

/// One stored flag value (global when `workspace_id` is `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagSetting {
    pub name: String,
    pub workspace_id: Option<String>,
    pub enabled: bool,
    /// Unix seconds.
    pub updated_at: i64,
    /// User id.
    pub updated_by: String,
}

/// All values of one flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagView {
    pub name: String,
    pub global: Option<FlagSetting>,
    pub workspaces: Vec<FlagSetting>,
}

/// Groups settings (sorted by name, global first) into one view per flag.
pub fn group_flags(settings: Vec<FlagSetting>) -> Vec<FlagView> {
    let mut out: Vec<FlagView> = Vec::new();
    for s in settings {
        if out.last().is_none_or(|v| v.name != s.name) {
            out.push(FlagView {
                name: s.name.clone(),
                global: None,
                workspaces: Vec::new(),
            });
        }
        let Some(view) = out.last_mut() else { continue };
        if s.workspace_id.is_some() {
            view.workspaces.push(s);
        } else {
            view.global = Some(s);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuditItem {
    pub id: String,
    pub at: i64,
    pub actor: Operator,
    pub action: String,
    pub target: String,
    pub workspace_id: Option<String>,
    pub before: Value,
    pub after: Value,
    pub reason: Option<String>,
}

/// Counters of one UTC day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthDay {
    /// `YYYY-MM-DD`.
    pub day: String,
    pub counts: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    /// Newest first.
    pub days: Vec<HealthDay>,
    /// Well-known counters first, then any other counter seen, by name.
    pub counters: Vec<String>,
    /// Well-known counters no source feeds yet (shown as such, not as 0).
    pub not_connected: Vec<String>,
}

/// Most days the health view shows.
pub const MAX_HEALTH_DAYS: usize = 31;
pub const DEFAULT_HEALTH_DAYS: usize = 7;
