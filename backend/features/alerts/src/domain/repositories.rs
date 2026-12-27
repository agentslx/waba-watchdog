//! Ports of the `alerts` domain. Impls live in `data/`.

use std::any::Any;
use std::sync::Arc;

use async_trait::async_trait;

use crate::domain::entities::alert::{Alert, AlertKind, AlertState};
use crate::domain::entities::channel::{Address, Channel, ResolvedChannel};
use crate::domain::entities::delivery::{Delivery, SendOutcome};
use crate::domain::entities::message::{OutgoingMessage, RenderedAlert};
use crate::domain::entities::playbook::Playbook;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Another writer changed the same item meanwhile (or it exists).
    #[error("changed concurrently")]
    Conflict,
    #[error("storage error: {0}")]
    Storage(String),
}

/// Opaque version of a stored item (optimistic concurrency); only the
/// repository that made it can read it.
#[derive(Clone)]
pub struct Rev(pub Arc<dyn Any + Send + Sync>);

impl std::fmt::Debug for Rev {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rev(..)")
    }
}

#[derive(Debug, Clone)]
pub struct Stored<T> {
    pub item: T,
    pub rev: Rev,
}

/// Opening an Alert, all-or-nothing: the Alert, its active key, the
/// signal marker, its Deliveries and the Alerts it supersedes (resolved,
/// active keys released). `Conflict` when the signal was recorded or an
/// active key or superseded Alert changed meanwhile.
#[derive(Debug, Clone)]
pub struct OpenAlert {
    pub alert: Alert,
    pub deliveries: Vec<Delivery>,
    pub superseded: Vec<Stored<Alert>>,
}

/// A later signal joins the active Alert: the marker and the Alert's repeat
/// count, all-or-nothing.
#[derive(Debug, Clone)]
pub struct JoinAlert {
    pub signal_id: String,
    pub alert: Stored<Alert>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlertFilter {
    pub state: Option<AlertState>,
    pub kind: Option<AlertKind>,
}

#[async_trait]
pub trait AlertRepository: Send + Sync {
    /// The signal (event id) was handled before.
    async fn signal_seen(&self, workspace_id: &str, signal_id: &str) -> Result<bool, StoreError>;
    /// The active (open or acknowledged) Alert holding `dedupe_key`.
    async fn active(
        &self,
        workspace_id: &str,
        dedupe_key: &str,
    ) -> Result<Option<Stored<Alert>>, StoreError>;
    async fn open(&self, change: &OpenAlert) -> Result<(), StoreError>;
    async fn join(&self, change: &JoinAlert) -> Result<(), StoreError>;
    async fn get(
        &self,
        workspace_id: &str,
        alert_id: &str,
    ) -> Result<Option<Stored<Alert>>, StoreError>;
    /// Saves a changed Alert if it is still at `rev`; a resolved one
    /// releases its active key in the same write.
    async fn update(&self, alert: &Alert, rev: &Rev) -> Result<(), StoreError>;
    /// Newest first; `cursor` from the previous page.
    async fn list(
        &self,
        workspace_id: &str,
        filter: &AlertFilter,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<Alert>, Option<String>), StoreError>;
}

/// The outbox.
#[async_trait]
pub trait OutboxRepository: Send + Sync {
    /// Pending Deliveries due at `now`, every Workspace, oldest first.
    async fn due(&self, now: i64, limit: usize) -> Result<Vec<Delivery>, StoreError>;
    async fn of_alert(
        &self,
        workspace_id: &str,
        alert_id: &str,
    ) -> Result<Vec<Delivery>, StoreError>;
    async fn get(
        &self,
        workspace_id: &str,
        alert_id: &str,
        channel_id: &str,
    ) -> Result<Option<Stored<Delivery>>, StoreError>;
    /// Writes `delivery` if still at `rev` (`Conflict` otherwise).
    async fn save(&self, delivery: &Delivery, rev: &Rev) -> Result<Rev, StoreError>;
}

/// The Workspace's Channels and the addresses behind them.
#[async_trait]
pub trait ChannelDirectory: Send + Sync {
    async fn channels(&self, workspace_id: &str) -> Result<Vec<Channel>, StoreError>;
    /// `None`: the Channel is gone (or its recipient, e.g. no owner email).
    async fn resolve(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> Result<Option<ResolvedChannel>, StoreError>;
}

/// Workspace facts the texts need.
#[async_trait]
pub trait WorkspaceDirectory: Send + Sync {
    /// The user's Workspace (`None` before `GET /workspace`).
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError>;
    /// IANA time zone of the Workspace (dates in texts); `UTC` if unknown.
    async fn timezone(&self, workspace_id: &str) -> Result<String, StoreError>;
}

/// Localized texts of an Alert and its Playbook.
pub trait AlertRenderer: Send + Sync {
    fn render(
        &self,
        alert: &Alert,
        playbook: &Playbook,
        locale: &str,
        timezone: &str,
    ) -> RenderedAlert;
}

/// Sends one message to one address.
#[async_trait]
pub trait AlertSender: Send + Sync {
    async fn send(&self, to: &Address, message: &OutgoingMessage) -> SendOutcome;
}

/// Delivery health for the operator (admin health view).
#[async_trait]
pub trait DeliveryHealth: Send + Sync {
    /// A Delivery failed for good (best effort).
    async fn failed(&self);
}

#[async_trait]
pub trait FeatureFlags: Send + Sync {
    async fn enabled(&self, name: &str, workspace_id: &str) -> bool;
}
