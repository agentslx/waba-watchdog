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

use infra_db::{Entity, Index, Key};
use serde::{Deserialize, Serialize};

use crate::domain::entities::alert::Alert;
use crate::domain::entities::delivery::{Delivery, DeliveryStatus};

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
