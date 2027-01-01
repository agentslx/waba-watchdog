//! Observations: facts about Meta assets, from any Data Mode, published on
//! the event bus by `ingest` (webhooks) and later by pollers.
//!
//! This module is the event schema other domains depend on (they never
//! depend on `ingest`). On the bus each Observation is one envelope:
//! `type` = [`Observation::event_type`], `version` = [`VERSION`], `payload`
//! = the inner struct as JSON (e.g. [`MessageStatus`]). Decode with
//! `envelope.decode::<MessageStatus>()` after matching `type`.
//!
//! Meta ids are strings everywhere (template ids exceed 2^53). Category,
//! quality and pricing values are Meta's raw strings (Meta adds values over
//! time; consumers normalize, e.g. `authentication-international`).
//! Breaking a payload shape means a new [`VERSION`] for that event type.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `observation.*` event type.
/// 2: `MessageStatus.recipient_id` (a phone number) replaced by
/// `recipient_country` + `recipient_hash`.
pub const VERSION: u32 = 2;

/// Event types on the bus (SNS filter attribute `event_type`).
pub mod event_types {
    pub const MESSAGE_STATUS: &str = "observation.message_status";
    pub const TEMPLATE_CATEGORY_UPDATE: &str = "observation.template_category_update";
    pub const PHONE_QUALITY_UPDATE: &str = "observation.phone_quality_update";
    pub const TEMPLATE_QUALITY_UPDATE: &str = "observation.template_quality_update";
    /// A Template as read from the Graph API (Polling, discovery).
    pub const TEMPLATE_STATE: &str = "observation.template_state";
}

/// Meta error code of a Frequency-Cap Failure.
pub const FREQUENCY_CAP_ERROR_CODE: i64 = 131049;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    MessageStatus(MessageStatus),
    TemplateCategoryUpdate(TemplateCategoryUpdate),
    PhoneQualityUpdate(PhoneQualityUpdate),
    TemplateQualityUpdate(TemplateQualityUpdate),
    TemplateState(TemplateState),
}

impl Observation {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::MessageStatus(_) => event_types::MESSAGE_STATUS,
            Self::TemplateCategoryUpdate(_) => event_types::TEMPLATE_CATEGORY_UPDATE,
            Self::PhoneQualityUpdate(_) => event_types::PHONE_QUALITY_UPDATE,
            Self::TemplateQualityUpdate(_) => event_types::TEMPLATE_QUALITY_UPDATE,
            Self::TemplateState(_) => event_types::TEMPLATE_STATE,
        }
    }

    /// Identifies the fact: the same fact seen twice (any source, any
    /// payload) has the same key, so it is stored and published once.
    pub fn natural_key(&self) -> String {
        match self {
            Self::MessageStatus(s) => format!("message_status|{}|{}", s.wamid, s.status.as_str()),
            Self::TemplateCategoryUpdate(u) => {
                let t = &u.template;
                match &u.reclassification {
                    Reclassification::Impending {
                        current_category,
                        correct_category,
                        ..
                    } => format!(
                        "template_category|{}|{}|impending|{current_category}|{correct_category}",
                        t.waba_id, t.template_id
                    ),
                    Reclassification::Applied {
                        previous_category,
                        new_category,
                    } => format!(
                        "template_category|{}|{}|applied|{}|{new_category}",
                        t.waba_id,
                        t.template_id,
                        previous_category.as_deref().unwrap_or_default()
                    ),
                }
            }
            Self::PhoneQualityUpdate(u) => format!(
                "phone_quality|{}|{}|{}|{}",
                u.waba_id, u.display_phone_number, u.event, u.observed_at
            ),
            Self::TemplateQualityUpdate(u) => format!(
                "template_quality|{}|{}|{}|{}|{}",
                u.template.waba_id,
                u.template.template_id,
                u.previous_quality_score.as_deref().unwrap_or_default(),
                u.new_quality_score,
                u.observed_at
            ),
            // Same state read twice (any poll) = one fact. The category part
            // is the spec's key `(template_id, category, correct_category)`;
            // status and content hash make a content-only change a new fact
            // too (a snapshot is kept at every change).
            Self::TemplateState(s) => format!(
                "template_state|{}|{}|{}|{}|{}|{}",
                s.template.waba_id,
                s.template.template_id,
                s.category.as_deref().unwrap_or_default(),
                s.correct_category.as_deref().unwrap_or_default(),
                s.status.as_deref().unwrap_or_default(),
                s.content_sha256
            ),
        }
    }

    /// Unix seconds when the fact happened (Meta's timestamp when given).
    pub fn occurred_at(&self) -> i64 {
        match self {
            Self::MessageStatus(s) => s.timestamp,
            Self::TemplateCategoryUpdate(u) => u.observed_at,
            Self::PhoneQualityUpdate(u) => u.observed_at,
            Self::TemplateQualityUpdate(u) => u.observed_at,
            Self::TemplateState(s) => s.observed_at,
        }
    }
}

/// One status of one sent message (`messages` webhook `statuses[]`).
/// Statuses arrive duplicated and out of order (`read` without `delivered`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageStatus {
    pub waba_id: String,
    pub phone_number_id: Option<String>,
    /// Pseudonym of Meta's message id, not the raw `wamid` (which often
    /// embeds the recipient's number): `"<key version>:<hex>"`, stable
    /// within one Workspace and one key version, so it still keys dedupe
    /// and per-message billing. Compare for equality only.
    pub wamid: String,
    pub status: MessageStatusKind,
    /// Unix seconds (Meta's status timestamp).
    pub timestamp: i64,
    /// ISO 3166 alpha-2 country of the recipient's phone number (drives the
    /// Market). `None` when unknown: never guessed. The number itself never
    /// leaves `ingest`.
    pub recipient_country: Option<String>,
    /// Recipient Hash: `"<key version>:<hex>"`, a keyed pseudonym of the
    /// recipient, stable within one Workspace and one key version. Compare
    /// for equality only (per-recipient counts); never reversible.
    pub recipient_hash: Option<String>,
    /// On `sent` and on one of `delivered`/`read`.
    pub pricing: Option<Pricing>,
    #[serde(default)]
    pub errors: Vec<MessageError>,
    /// Template id when Meta's status carries it (template volume without
    /// the per-template analytics opt-in).
    #[serde(default)]
    pub template_id: Option<String>,
}

impl MessageStatus {
    pub fn is_frequency_cap_failure(&self) -> bool {
        self.status == MessageStatusKind::Failed
            && self
                .errors
                .iter()
                .any(|e| e.code == FREQUENCY_CAP_ERROR_CODE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatusKind {
    Sent,
    Delivered,
    Read,
    Failed,
}

impl MessageStatusKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Delivered => "delivered",
            Self::Read => "read",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "sent" => Self::Sent,
            "delivered" => Self::Delivered,
            "read" => Self::Read,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// `statuses[].pricing`. `billable` is being deprecated by Meta: use
/// `pricing_type` + `category`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pricing {
    pub pricing_model: Option<String>,
    pub category: Option<String>,
    /// Meta's `type`: `regular`, `free_customer_service`, `free_entry_point`, ...
    #[serde(rename = "type")]
    pub pricing_type: Option<String>,
    /// `free_tier`, `paid_exempt`, ...
    pub subtype: Option<String>,
    pub billable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageError {
    pub code: i64,
    pub title: Option<String>,
    pub message: Option<String>,
    /// `error_data.details`.
    pub details: Option<String>,
}

/// A Template as named by Meta webhooks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRef {
    pub waba_id: String,
    pub template_id: String,
    pub name: Option<String>,
    pub language: Option<String>,
}

/// `template_category_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateCategoryUpdate {
    pub template: TemplateRef,
    /// Unix seconds (webhook entry time, else arrival).
    pub observed_at: i64,
    pub reclassification: Reclassification,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reclassification {
    /// Impending Reclassification: announced, not yet in effect. From
    /// Meta's `new_category` (= current!) and `correct_category`.
    Impending {
        current_category: String,
        correct_category: String,
        /// `category_update_timestamp`: when the change applies.
        applies_at: Option<i64>,
    },
    /// Applied Reclassification. `previous_category` is sometimes missing:
    /// diff against stored template state.
    Applied {
        previous_category: Option<String>,
        new_category: String,
    },
}

/// `phone_number_quality_update`. `event` is Meta's raw value (`FLAGGED`,
/// `DOWNGRADE`, `ONBOARDING`, ...; new values appear).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneQualityUpdate {
    pub waba_id: String,
    pub display_phone_number: String,
    pub event: String,
    /// Deprecated by Meta (Feb 2026), kept while sent.
    pub current_limit: Option<String>,
    pub old_limit: Option<String>,
    /// Number or `TIER_*` string, as text.
    pub max_daily_conversations_per_business: Option<String>,
    pub observed_at: i64,
}

/// `message_template_quality_update` (`GREEN|YELLOW|RED|UNKNOWN`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateQualityUpdate {
    pub template: TemplateRef,
    pub previous_quality_score: Option<String>,
    pub new_quality_score: String,
    pub observed_at: i64,
}

/// A Template's full state as read from the Graph API (`message_templates`),
/// by a poll or at discovery. `templates` diffs it against its stored state
/// (Reclassification detection, snapshots). Categories are Meta's raw
/// strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateState {
    pub template: TemplateRef,
    pub status: Option<String>,
    pub category: Option<String>,
    /// Set by Meta when it considers another Category right (Impending
    /// Reclassification while it differs from `category`).
    pub correct_category: Option<String>,
    /// Meta's Category before its last change, when it gives one.
    pub previous_category: Option<String>,
    /// Meta's `components` array as JSON text (Template content: header,
    /// body, footer, buttons). `None` when Meta sent none.
    pub components: Option<String>,
    /// Hex SHA-256 of `components` (empty when none): content changes.
    pub content_sha256: String,
    /// Unix seconds: when it was read.
    pub observed_at: i64,
}
