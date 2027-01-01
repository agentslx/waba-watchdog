//! Tables of the `alerts` feature, all keyed under the Workspace.
//!
//! - `alert`: key `<workspace>` / `<alert id>` (ids sort by creation time,
//!   so a reverse partition query lists newest first). Indexes
//!   `alerts_by_state` (`<workspace>|<state>`) and `alerts_by_kind`
//!   (`<workspace>|<kind>`), both sorted by id. Kept (no TTL).
//! - `alert_signal`: dedupe marker per signal (event id), key `<workspace>`
//!   / `<event id>`, 7 days (dedupe key retention).
//! - `alert_active`: the active Alert per dedupe key (type + Template), key
//!   `<workspace>` / `<dedupe key>`; deleted when the Alert resolves.
//! - `alert_delivery`: the outbox, key `<workspace>` / `<alert id>#<channel
//!   id>`. Sparse index `due_deliveries` (one partition, sorted by due time)
//!   holds pending rows only: the scheduled run reads due rows of every
//!   Workspace with one range query. Kept with the Alert.
//! - `alert_threshold_default` / `alert_threshold_override`: Alert
//!   Threshold values set in admin (`global` partition) and per Workspace
//!   (`<workspace>` / `<threshold key>`). Kept until cleared.
//! - `alert_playbook_version`: operator Playbook texts, one immutable row
//!   per saved version, `<variant>` / `<version:010>` (reverse query =
//!   newest). Kept: Alerts point at their version.
//! - `alert_frequency_cap_cooldown`: one cooldown marker per WABA for
//!   Frequency-Cap spike Alerts, `<workspace>` / `<waba_id>`, TTL at the end
//!   of the cooldown.

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::Alert;
use crate::domain::entities::delivery::{Delivery, DeliveryStatus};
use crate::domain::entities::playbook_content::{Operator, PlaybookVersion};
use crate::domain::entities::threshold::ThresholdValue;

/// Partition of [`AlertThresholdDefaultRow`] (one: a handful of rows).
pub const GLOBAL: &str = "global";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertThresholdDefaultRow {
    pub scope: String,
    pub key: String,
    pub value: ThresholdValue,
    pub updated_at: i64,
    pub updated_by: Operator,
    pub reason: Option<String>,
}

impl AlertThresholdDefaultRow {
    pub fn key_of(key: &str) -> Key {
        Key::new(GLOBAL, key)
    }
}

impl Entity for AlertThresholdDefaultRow {
    const TABLE: &'static str = "alert_threshold_default";

    fn key(&self) -> Key {
        Key::new(&self.scope, &self.key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertThresholdOverrideRow {
    pub workspace_id: String,
    pub key: String,
    pub value: ThresholdValue,
    pub updated_at: i64,
    pub updated_by: Operator,
}

impl AlertThresholdOverrideRow {
    pub fn key_of(workspace_id: &str, key: &str) -> Key {
        Key::new(workspace_id, key)
    }
}

impl Entity for AlertThresholdOverrideRow {
    const TABLE: &'static str = "alert_threshold_override";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybookVersionRow {
    pub variant: String,
    pub sort: String,
    pub version: PlaybookVersion,
}

impl PlaybookVersionRow {
    pub fn new(v: &PlaybookVersion) -> Self {
        PlaybookVersionRow {
            variant: v.variant.clone(),
            sort: Self::sort_of(v.version),
            version: v.clone(),
        }
    }

    pub fn sort_of(version: u32) -> String {
        format!("{version:010}")
    }

    pub fn key_of(variant: &str, version: u32) -> Key {
        Key::new(variant, Self::sort_of(version))
    }
}

impl Entity for PlaybookVersionRow {
    const TABLE: &'static str = "alert_playbook_version";

    fn key(&self) -> Key {
        Key::new(&self.variant, &self.sort)
    }
}

pub const ALERTS_BY_STATE: Index = Index::new("alerts_by_state");
pub const ALERTS_BY_KIND: Index = Index::new("alerts_by_kind");
pub const DUE_DELIVERIES: Index = Index::new("due_deliveries");
/// The one partition of [`DUE_DELIVERIES`].
pub const DUE: &str = "due";
pub const SIGNAL_RETENTION_SECS: i64 = 7 * 86_400;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertRow {
    pub workspace_id: String,
    pub alert_id: String,
    pub alert: Alert,
}

impl AlertRow {
    pub fn new(alert: &Alert) -> Self {
        AlertRow {
            workspace_id: alert.workspace_id.clone(),
            alert_id: alert.id.clone(),
            alert: alert.clone(),
        }
    }

    pub fn key_of(workspace_id: &str, alert_id: &str) -> Key {
        Key::new(workspace_id, alert_id)
    }
}

pub fn state_partition(workspace_id: &str, state: &str) -> String {
    format!("{workspace_id}|{state}")
}

pub fn kind_partition(workspace_id: &str, kind: &str) -> String {
    format!("{workspace_id}|{kind}")
}

impl Entity for AlertRow {
    const TABLE: &'static str = "alert";
    const INDEXES: &'static [Index] = &[ALERTS_BY_STATE, ALERTS_BY_KIND];

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.alert_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        if *index == ALERTS_BY_STATE {
            Some(Key::new(
                state_partition(&self.workspace_id, self.alert.state.as_str()),
                &self.alert_id,
            ))
        } else if *index == ALERTS_BY_KIND {
            Some(Key::new(
                kind_partition(&self.workspace_id, self.alert.kind.as_str()),
                &self.alert_id,
            ))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertSignalRow {
    pub workspace_id: String,
    pub signal_id: String,
    pub alert_id: String,
    pub at: i64,
}

impl AlertSignalRow {
    pub fn key_of(workspace_id: &str, signal_id: &str) -> Key {
        Key::new(workspace_id, signal_id)
    }
}

impl Entity for AlertSignalRow {
    const TABLE: &'static str = "alert_signal";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.signal_id)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.at + SIGNAL_RETENTION_SECS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertFrequencyCapCooldownRow {
    pub workspace_id: String,
    pub waba_id: String,
    pub until: i64,
}

impl AlertFrequencyCapCooldownRow {
    pub fn key_of(workspace_id: &str, waba_id: &str) -> Key {
        Key::new(workspace_id, waba_id)
    }
}

impl Entity for AlertFrequencyCapCooldownRow {
    const TABLE: &'static str = "alert_frequency_cap_cooldown";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.waba_id)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.until)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertActiveRow {
    pub workspace_id: String,
    pub dedupe_key: String,
    pub alert_id: String,
}

impl AlertActiveRow {
    pub fn key_of(workspace_id: &str, dedupe_key: &str) -> Key {
        Key::new(workspace_id, dedupe_key)
    }
}

impl Entity for AlertActiveRow {
    const TABLE: &'static str = "alert_active";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.dedupe_key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryRow {
    pub workspace_id: String,
    pub delivery_id: String,
    pub delivery: Delivery,
}

impl DeliveryRow {
    pub fn new(d: &Delivery) -> Self {
        DeliveryRow {
            workspace_id: d.workspace_id.clone(),
            delivery_id: Self::id(&d.alert_id, &d.channel_id),
            delivery: d.clone(),
        }
    }

    pub fn id(alert_id: &str, channel_id: &str) -> String {
        format!("{alert_id}#{channel_id}")
    }

    pub fn key_of(workspace_id: &str, alert_id: &str, channel_id: &str) -> Key {
        Key::new(workspace_id, Self::id(alert_id, channel_id))
    }
}

/// Sort key in [`DUE_DELIVERIES`]: due time first (10 digits).
pub fn due_sort(at: i64, workspace_id: &str, delivery_id: &str) -> String {
    format!("{:010}#{workspace_id}#{delivery_id}", at.max(0))
}

impl Entity for DeliveryRow {
    const TABLE: &'static str = "alert_delivery";
    const INDEXES: &'static [Index] = &[DUE_DELIVERIES];

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.delivery_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        let d = &self.delivery;
        match (d.status, d.next_attempt_at) {
            (DeliveryStatus::Pending, Some(at)) if *index == DUE_DELIVERIES => Some(Key::new(
                DUE,
                due_sort(at, &self.workspace_id, &self.delivery_id),
            )),
            _ => None,
        }
    }
}
