//! Phone Number Quality Rating and its change signal. `ingest` keeps the
//! current rating per Phone Number (poll and webhook) and publishes
//! [`PhoneQualityChanged`] on a downgrade or a recovery; `alerts` opens and
//! auto-resolves the quality Alert (ticket 27). Other domains depend on
//! this schema, never on the `ingest` crate.

use serde::{Deserialize, Serialize};

/// Payload schema version of every `phone_quality.*` event type.
pub const VERSION: u32 = 1;

pub mod event_types {
    /// Payload [`super::PhoneQualityChanged`]. Envelope id =
    /// [`super::PhoneQualityChanged::event_id`].
    pub const PHONE_QUALITY_CHANGED: &str = "phone_quality.changed";
}

/// A known Quality Rating. Meta's `UNKNOWN` (new or low-volume numbers),
/// `NA` and anything new are not a rating: [`QualityRating::parse`] gives
/// `None`, and they are never ranked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QualityRating {
    Red,
    Yellow,
    Green,
}

impl QualityRating {
    /// Meta's spelling (`GREEN`, `YELLOW`, `RED`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Green => "GREEN",
            Self::Yellow => "YELLOW",
            Self::Red => "RED",
        }
    }

    /// Meta's raw value, case-insensitive. `UNKNOWN`, `NA`, `""` and new
    /// values: `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "GREEN" => Some(Self::Green),
            "YELLOW" => Some(Self::Yellow),
            "RED" => Some(Self::Red),
            _ => None,
        }
    }

    /// Higher is better (RED 0 < YELLOW 1 < GREEN 2).
    pub fn rank(self) -> u8 {
        match self {
            Self::Red => 0,
            Self::Yellow => 1,
            Self::Green => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityChangeKind {
    /// The rating went down (GREEN -> YELLOW, YELLOW -> RED, GREEN -> RED),
    /// or the first reading of a number is already below GREEN
    /// (`first_seen`).
    Downgrade,
    /// The rating went up.
    Recovery,
}

impl QualityChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Downgrade => "downgrade",
            Self::Recovery => "recovery",
        }
    }
}

/// One Quality Rating change of one Phone Number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneQualityChanged {
    pub workspace_id: String,
    pub waba_id: String,
    pub phone_number_id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    pub kind: QualityChangeKind,
    /// The last known rating before; `None` on a first reading.
    pub from_rating: Option<QualityRating>,
    pub to_rating: QualityRating,
    /// Unix seconds: when the new rating was read.
    pub detected_at: i64,
    /// Revision of the Phone Number's stored quality state this change
    /// created (unique per change: the same change published twice has
    /// one id).
    pub revision: u32,
    /// Found on the first reading of the number (connect / first poll), so
    /// it may be older than the connection.
    pub first_seen: bool,
}

impl PhoneQualityChanged {
    /// Stable per (Workspace, Phone Number, revision).
    pub fn event_id(&self) -> String {
        format!(
            "phone_quality:{}:{}:{}",
            self.workspace_id, self.phone_number_id, self.revision
        )
    }
}
