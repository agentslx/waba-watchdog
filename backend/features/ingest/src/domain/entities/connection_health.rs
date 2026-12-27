//! Connection health per WABA: is monitoring working? Built from signals
//! the data paths record (webhook events, polls, errors, the webhook
//! subscription) and judged per Data Mode by [`assess`].

use serde_json::Value;

use crate::domain::entities::connection::{DataMode, is_meta_id};

/// Polls run at least daily (Safety Poll); two missed days is stale.
pub const POLL_STALE_AFTER_SECS: i64 = 2 * 24 * 3600;

/// Which data path a problem belongs to. A success on the same path clears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    /// Meta pushes to us (Webhook, Tech Provider).
    Push,
    /// We call Graph API with the user's token.
    Poll,
}

/// A problem shown to the user (wire value = [`IssueCode::as_str`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueCode {
    /// A webhook arrived with a signature that the stored App Secret does
    /// not match (wrong App Secret, or another app posts to the URL).
    WebhookSignatureInvalid,
    /// A signed webhook could not be stored or published (Meta retries).
    WebhookProcessingFailed,
    /// Meta rejects the system user token (expired, revoked).
    TokenRejected,
    /// The token can no longer read the WABA.
    WabaNotAccessible,
    MetaRateLimited,
    MetaUnavailable,
}

impl IssueCode {
    pub const ALL: &'static [IssueCode] = &[
        IssueCode::WebhookSignatureInvalid,
        IssueCode::WebhookProcessingFailed,
        IssueCode::TokenRejected,
        IssueCode::WabaNotAccessible,
        IssueCode::MetaRateLimited,
        IssueCode::MetaUnavailable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            IssueCode::WebhookSignatureInvalid => "webhook_signature_invalid",
            IssueCode::WebhookProcessingFailed => "webhook_processing_failed",
            IssueCode::TokenRejected => "token_rejected",
            IssueCode::WabaNotAccessible => "waba_not_accessible",
            IssueCode::MetaRateLimited => "meta_rate_limited",
            IssueCode::MetaUnavailable => "meta_unavailable",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == s)
    }

    pub fn path(self) -> Path {
        match self {
            IssueCode::WebhookSignatureInvalid | IssueCode::WebhookProcessingFailed => Path::Push,
            _ => Path::Poll,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthIssue {
    pub code: IssueCode,
    /// Unix seconds.
    pub at: i64,
}

/// Result of subscribing the user's app to a WABA (`subscribed_apps`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionStatus {
    Subscribed,
    /// Meta refused: the token may not manage the WABA's subscriptions.
    NotPermitted,
    /// The token was created in another Meta app than the one receiving
    /// webhooks, so subscribing would subscribe the wrong app.
    TokenFromOtherApp,
    /// Meta rejects the token, or the connection has none.
    TokenRejected,
    /// Meta busy or unreachable: try again later.
    Failed,
}

impl SubscriptionStatus {
    pub const ALL: &'static [SubscriptionStatus] = &[
        SubscriptionStatus::Subscribed,
        SubscriptionStatus::NotPermitted,
        SubscriptionStatus::TokenFromOtherApp,
        SubscriptionStatus::TokenRejected,
        SubscriptionStatus::Failed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SubscriptionStatus::Subscribed => "subscribed",
            SubscriptionStatus::NotPermitted => "not_permitted",
            SubscriptionStatus::TokenFromOtherApp => "token_from_other_app",
            SubscriptionStatus::TokenRejected => "token_rejected",
            SubscriptionStatus::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.as_str() == s)
    }
}

/// What a data path reports. Recorded per WABA, or for the whole
/// connection when the WABA is unknown (e.g. a bad signature: the body is
/// not trusted, so neither are its WABA ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// A signed webhook for the WABA was accepted.
    Event {
        at: i64,
    },
    /// A Graph API read of the WABA succeeded (discovery, rotation check,
    /// scheduled polls).
    Poll {
        at: i64,
    },
    Issue(HealthIssue),
    Subscription {
        status: SubscriptionStatus,
        at: i64,
    },
}

/// Where a signal applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthScope {
    Connection,
    Waba(String),
}

/// The signals of one WABA (connection-wide issues merged in).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WabaHealth {
    pub last_event_at: Option<i64>,
    pub last_poll_at: Option<i64>,
    pub last_error: Option<HealthIssue>,
    /// Status and Unix seconds of the last subscription attempt.
    pub subscription: Option<(SubscriptionStatus, i64)>,
}

impl WabaHealth {
    /// Keeps the newer of the two issues.
    pub fn merge_issue(&mut self, other: Option<HealthIssue>) {
        if let Some(o) = other
            && self.last_error.is_none_or(|e| o.at > e.at)
        {
            self.last_error = Some(o);
        }
    }
}

/// How monitoring of one WABA is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthState {
    Healthy,
    /// Webhook set up, but Meta has not pushed anything yet.
    AwaitingFirstEvent,
    /// No successful poll for [`POLL_STALE_AFTER_SECS`] (Polling mode).
    Stale,
    /// The last thing that happened on a path in use was an error.
    Failing,
}

impl HealthState {
    pub fn as_str(self) -> &'static str {
        match self {
            HealthState::Healthy => "healthy",
            HealthState::AwaitingFirstEvent => "awaiting_first_event",
            HealthState::Stale => "stale",
            HealthState::Failing => "failing",
        }
    }
}

/// Judges one WABA. An issue counts while no later success happened on its
/// path; push issues count only in a push Data Mode.
pub fn assess(mode: DataMode, h: &WabaHealth, now: i64) -> HealthState {
    if let Some(issue) = h.last_error {
        let last_success = match issue.code.path() {
            Path::Push => h.last_event_at,
            Path::Poll => h.last_poll_at,
        };
        let applies = issue.code.path() == Path::Poll || mode.receives_push();
        if applies && last_success.is_none_or(|at| issue.at > at) {
            return HealthState::Failing;
        }
    }
    if mode.receives_push() {
        return match h.last_event_at {
            Some(_) => HealthState::Healthy,
            None => HealthState::AwaitingFirstEvent,
        };
    }
    match h.last_poll_at {
        Some(at) if now - at <= POLL_STALE_AFTER_SECS => HealthState::Healthy,
        _ => HealthState::Stale,
    }
}

/// WABA ids of a webhook body (`entry[].id`), deduplicated, in order. Only
/// for `whatsapp_business_account` payloads; anything unreadable is skipped.
pub fn waba_ids_in_payload(body: &str) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    if root["object"] != "whatsapp_business_account" {
        return Vec::new();
    }
    let mut ids: Vec<String> = Vec::new();
    for entry in root["entry"].as_array().into_iter().flatten() {
        let id = match &entry["id"] {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) if n.is_u64() => Some(n.to_string()),
            _ => None,
        };
        if let Some(id) = id.filter(|id| is_meta_id(id))
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids
}
