//! Ports of the `alerts` domain. Impls live in `data/`.

use std::any::Any;
use std::sync::Arc;

use async_trait::async_trait;

use crate::domain::entities::alert::{Alert, AlertKind, AlertState};
use crate::domain::entities::channel::{
    Address, Channel, ChannelKind, ChannelSettings, ResolvedChannel,
};
use crate::domain::entities::delivery::{Delivery, SendOutcome};
use crate::domain::entities::message::{OutgoingMessage, RenderedAlert};
use crate::domain::entities::playbook::{Playbook, PlaybookVariant};
use crate::domain::entities::playbook_content::{LocaleTexts, Operator, PlaybookVersion};
use crate::domain::entities::telegram_link::{LinkState, TelegramLink};
use crate::domain::entities::threshold::ThresholdValue;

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

    /// Claims the Frequency-Cap spike cooldown of one WABA for `secs`.
    /// `false` while a cooldown is still running.
    async fn claim_frequency_cap_cooldown(
        &self,
        workspace_id: &str,
        waba_id: &str,
        now: i64,
        secs: i64,
    ) -> Result<bool, StoreError>;

    /// Releases the cooldown after the Alert could not be saved (SNS retry).
    async fn release_frequency_cap_cooldown(
        &self,
        workspace_id: &str,
        waba_id: &str,
    ) -> Result<(), StoreError>;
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

/// Stored Channel settings (ticket 25). The owner email Channel has a row
/// only once a Member changed it.
#[async_trait]
pub trait ChannelRepository: Send + Sync {
    /// Every stored Channel of the Workspace (any order).
    async fn list(&self, workspace_id: &str) -> Result<Vec<ChannelSettings>, StoreError>;
    async fn get(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> Result<Option<Stored<ChannelSettings>>, StoreError>;
    /// Writes `settings`: new (`rev: None`, `Conflict` if it exists) or
    /// still at `rev`.
    async fn save(&self, settings: &ChannelSettings, rev: Option<&Rev>) -> Result<(), StoreError>;
    async fn delete(&self, workspace_id: &str, channel_id: &str) -> Result<(), StoreError>;
    /// Starts a test-send cooldown of `secs`; `false` while one runs.
    async fn claim_test(
        &self,
        workspace_id: &str,
        channel_id: &str,
        now: i64,
        secs: i64,
    ) -> Result<bool, StoreError>;
}

/// New Action Webhook signing secrets (`whsec_` + 64 hex, OS randomness).
pub trait SecretGenerator: Send + Sync {
    fn signing_secret(&self) -> String;
}

/// SSRF guard for user-pasted webhook URLs (the Channel's own host and
/// path only, https).
pub trait WebhookUrls: Send + Sync {
    fn allowed(&self, kind: ChannelKind, url: &str) -> bool;
}

/// Telegram chat linking through the product bot (`entities::telegram_link`).
#[async_trait]
pub trait TelegramLinks: Send + Sync {
    /// The product bot is configured.
    fn available(&self) -> bool;
    /// A new one-time link code for the Workspace.
    async fn start(&self, workspace_id: &str, now: i64) -> Result<TelegramLink, StoreError>;
    /// Whether a chat sent the code yet (reads the bot's new messages).
    async fn check(
        &self,
        workspace_id: &str,
        code: &str,
        now: i64,
    ) -> Result<LinkState, StoreError>;
    /// The code was used (best effort).
    async fn consume(&self, code: &str);
}

/// Channel texts that are not about one Alert.
pub trait ChannelTexts: Send + Sync {
    /// The 'send test' message.
    fn test_message(&self, locale: &str, channel_name: &str) -> OutgoingMessage;
    /// Footer of Alert messages to an added Channel (the owner email has
    /// its own).
    fn channel_footer(&self, locale: &str) -> String;
}

/// Workspace facts the texts need.
#[async_trait]
pub trait WorkspaceDirectory: Send + Sync {
    /// The user's Workspace (`None` before `GET /workspace`).
    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, StoreError>;
    /// IANA time zone of the Workspace (dates in texts); `UTC` if unknown.
    async fn timezone(&self, workspace_id: &str) -> Result<String, StoreError>;
    /// The user's Workspace and whether they may change its settings (the
    /// owner); `None` before `GET /workspace`.
    async fn membership(&self, user_id: &str) -> Result<Option<(String, bool)>, StoreError> {
        Ok(self.workspace_of(user_id).await?.map(|ws| (ws, false)))
    }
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

    /// The built-in texts of a variant in `locale`, placeholders left as
    /// `{template}` etc. (what the admin editor shows next to each field).
    fn built_in(&self, variant: PlaybookVariant, locale: &str) -> LocaleTexts;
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

/// A stored threshold value (admin default or Workspace override).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredThreshold {
    pub key: String,
    pub value: ThresholdValue,
    pub updated_at: i64,
    pub updated_by: Operator,
    pub reason: Option<String>,
}

/// An admin default set (`after: Some`) or cleared, with its audit entry,
/// all-or-nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminThresholdChange {
    pub key: String,
    pub before: Option<ThresholdValue>,
    pub after: Option<StoredThreshold>,
    pub operator: Operator,
    pub reason: Option<String>,
    pub at: i64,
}

/// Admin defaults (global) and Workspace overrides of Alert Thresholds.
#[async_trait]
pub trait ThresholdRepository: Send + Sync {
    async fn admin_defaults(&self) -> Result<Vec<StoredThreshold>, StoreError>;
    async fn workspace_overrides(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<StoredThreshold>, StoreError>;
    async fn set_admin_default(&self, change: &AdminThresholdChange) -> Result<(), StoreError>;
    /// Sets (`Some`) or clears the Workspace override of `key`.
    async fn set_workspace_override(
        &self,
        workspace_id: &str,
        key: &str,
        value: Option<&StoredThreshold>,
    ) -> Result<(), StoreError>;
}

/// Versions of the operator's Playbook texts (immutable once saved).
#[async_trait]
pub trait PlaybookRepository: Send + Sync {
    /// The newest version of `variant` (`None`: never edited).
    async fn current(
        &self,
        variant: PlaybookVariant,
    ) -> Result<Option<PlaybookVersion>, StoreError>;
    async fn version(
        &self,
        variant: PlaybookVariant,
        version: u32,
    ) -> Result<Option<PlaybookVersion>, StoreError>;
    /// Newest first.
    async fn history(
        &self,
        variant: PlaybookVariant,
        limit: usize,
    ) -> Result<Vec<PlaybookVersion>, StoreError>;
    /// Saves `next` (the version after `previous`) with its audit entry,
    /// all-or-nothing; `Conflict` when that version number exists already
    /// (someone saved meanwhile).
    async fn save(
        &self,
        previous: Option<&PlaybookVersion>,
        next: &PlaybookVersion,
    ) -> Result<(), StoreError>;
}
