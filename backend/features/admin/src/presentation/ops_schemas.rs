//! Wire types of the operator tools (flags, audit, health).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::entities::ops::{AuditItem, FlagSetting, FlagView, HealthReport};

/// `PUT /admin/flags/{name}`. `enabled: null` (or missing) clears the
/// value. `reason` is required (audit log).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlagInput {
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FlagValueJson {
    pub enabled: bool,
    pub updated_at: i64,
    pub updated_by: String,
}

#[derive(Debug, Serialize)]
pub struct WorkspaceFlagJson {
    pub workspace_id: String,
    pub enabled: bool,
    pub updated_at: i64,
    pub updated_by: String,
}

#[derive(Debug, Serialize)]
pub struct FlagJson {
    pub name: &'static str,
    /// Catalog default (no override set).
    pub default: bool,
    /// `global` (one switch) or `workspace` (also per-Workspace overrides).
    pub scope: &'static str,
    /// The app reads it (`GET /workspace/features`).
    pub client_visible: bool,
    /// LLM or other paid calls: off by default and on read errors.
    pub costly: bool,
    /// Value for a Workspace without its own override.
    pub effective: bool,
    pub global: Option<FlagValueJson>,
    pub workspaces: Vec<WorkspaceFlagJson>,
}

impl From<FlagView> for FlagJson {
    fn from(v: FlagView) -> Self {
        let effective = v.effective_global();
        FlagJson {
            name: v.def.name,
            default: v.def.default,
            scope: v.def.scope.as_str(),
            client_visible: v.def.client_visible,
            costly: v.def.costly,
            effective,
            global: v.global.map(|g| FlagValueJson {
                enabled: g.enabled,
                updated_at: g.updated_at,
                updated_by: g.updated_by,
            }),
            workspaces: v
                .workspaces
                .into_iter()
                .map(|s: FlagSetting| WorkspaceFlagJson {
                    workspace_id: s.workspace_id.unwrap_or_default(),
                    enabled: s.enabled,
                    updated_at: s.updated_at,
                    updated_by: s.updated_by,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct FlagsResponse {
    pub items: Vec<FlagJson>,
}

/// `?workspace_id=&limit=&cursor=` of `GET /admin/audit`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditQueryParams {
    pub workspace_id: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ActorJson {
    pub id: String,
    pub email: String,
}

#[derive(Debug, Serialize)]
pub struct AuditJson {
    pub id: String,
    pub at: i64,
    pub actor: ActorJson,
    pub action: String,
    pub target: String,
    pub workspace_id: Option<String>,
    pub before: Value,
    pub after: Value,
    pub reason: Option<String>,
}

impl From<AuditItem> for AuditJson {
    fn from(i: AuditItem) -> Self {
        AuditJson {
            id: i.id,
            at: i.at,
            actor: ActorJson {
                id: i.actor.id,
                email: i.actor.email,
            },
            action: i.action,
            target: i.target,
            workspace_id: i.workspace_id,
            before: i.before,
            after: i.after,
            reason: i.reason,
        }
    }
}

/// `?days=` of `GET /admin/health`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthQuery {
    pub days: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct HealthDayJson {
    pub day: String,
    pub counters: BTreeMap<String, i64>,
}

/// AWS free-tier usage. Real numbers need CloudWatch / Free Tier API
/// access (later); never Cost Explorer (paid per request).
#[derive(Debug, Serialize)]
pub struct FreeTierJson {
    /// `not_connected` until a usage source is wired.
    pub status: &'static str,
    pub services: Vec<Value>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub days: Vec<HealthDayJson>,
    pub counters: Vec<String>,
    /// Counters nothing feeds yet: show "not measured", not 0.
    pub not_connected: Vec<String>,
    pub aws_free_tier: FreeTierJson,
}

impl From<HealthReport> for HealthResponse {
    fn from(r: HealthReport) -> Self {
        HealthResponse {
            days: r
                .days
                .into_iter()
                .map(|d| HealthDayJson {
                    day: d.day,
                    counters: d.counts,
                })
                .collect(),
            counters: r.counters,
            not_connected: r.not_connected,
            aws_free_tier: FreeTierJson {
                status: "not_connected",
                services: Vec::new(),
            },
        }
    }
}
