//! Wire types of `/connections`. Tokens go in, never out: responses carry
//! `token_last4` only. Error bodies are `{"code": "<snake_case>"}`.

use serde::{Deserialize, Serialize};

use crate::domain::entities::connection::{
    ConnectedWaba, ConnectionView, DataMode, PhoneNumber, WebhookSetup,
};
use crate::domain::entities::connection_health::{HealthIssue, WabaHealth, assess};
use crate::domain::usecases::manage_connections::Connected;
use crate::domain::usecases::webhook_mode::WebhookEnabled;

/// `POST /connections`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectBody {
    pub system_user_token: String,
    /// Only when Meta lists no WABA for the token (`waba_id_required`).
    #[serde(default)]
    pub waba_id: Option<String>,
}

/// `PUT /connections/{id}/token`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenBody {
    pub system_user_token: String,
}

/// `POST /connections/tech-provider` (Embedded Signup result).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TechProviderBody {
    /// Authorization code from `FB.login`.
    pub code: String,
    /// From Meta's session info message.
    pub waba_id: String,
    /// From Meta's session info message; not needed (all Phone Numbers of
    /// the WABA are discovered), accepted so the app can send it as is.
    #[serde(default)]
    pub phone_number_id: Option<String>,
}

/// `PUT /connections/{id}/webhook`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebhookBody {
    pub app_id: String,
    pub app_secret: String,
}

/// `PUT /connections/{id}/webhook` and `POST .../webhook/verify-token`:
/// the verify token is in this answer only.
#[derive(Serialize)]
pub struct WebhookEnabledOut {
    pub connection: ConnectionOut,
    pub verify_token: String,
}

/// `POST .../webhook/subscribe`, `DELETE .../webhook`.
#[derive(Serialize)]
pub struct ConnectionOnlyOut {
    pub connection: ConnectionOut,
}

#[derive(Serialize)]
pub struct ConnectionsOut {
    pub connections: Vec<ConnectionOut>,
}

/// `POST /connections` (201) and `PUT /connections/{id}/token` (200).
#[derive(Serialize)]
pub struct ConnectedOut {
    pub connection: ConnectionOut,
    /// False when the token can also send messages.
    pub read_only: bool,
}

#[derive(Serialize)]
pub struct ConnectionOut {
    pub id: String,
    /// `polling`, `webhook`, `tech_provider`.
    pub data_mode: &'static str,
    pub token_last4: Option<String>,
    pub created_at: i64,
    pub token_updated_at: Option<i64>,
    /// Set in Webhook mode.
    pub webhook: Option<WebhookOut>,
    pub wabas: Vec<WabaOut>,
}

#[derive(Serialize)]
pub struct WebhookOut {
    /// Callback path on the API origin: `/webhooks/meta/{connection_id}`.
    pub path: String,
    pub app_id: Option<String>,
    pub configured_at: Option<i64>,
}

#[derive(Serialize)]
pub struct IssueOut {
    pub code: &'static str,
    pub at: i64,
}

#[derive(Serialize)]
pub struct SubscriptionOut {
    /// `subscribed`, `not_permitted`, `token_from_other_app`,
    /// `token_rejected`, `failed`.
    pub status: &'static str,
    pub at: i64,
}

/// Connection health of one WABA.
#[derive(Serialize)]
pub struct HealthOut {
    /// `healthy`, `awaiting_first_event`, `stale`, `failing`.
    pub state: &'static str,
    pub last_event_at: Option<i64>,
    pub last_poll_at: Option<i64>,
    pub last_error: Option<IssueOut>,
    /// Webhook and Tech Provider modes only.
    pub subscription: Option<SubscriptionOut>,
}

#[derive(Serialize)]
pub struct WabaOut {
    pub id: String,
    pub name: Option<String>,
    pub currency: Option<String>,
    pub phone_numbers: Vec<PhoneNumberOut>,
    pub template_count: u32,
    pub discovered_at: i64,
    pub health: HealthOut,
}

#[derive(Serialize)]
pub struct PhoneNumberOut {
    pub id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    pub quality_rating: Option<String>,
    /// Unix seconds: last read of the rating from Meta.
    pub quality_checked_at: Option<i64>,
    /// Unix seconds: when the rating last changed.
    pub quality_changed_at: Option<i64>,
}

impl From<&PhoneNumber> for PhoneNumberOut {
    fn from(p: &PhoneNumber) -> Self {
        PhoneNumberOut {
            id: p.phone_number_id.clone(),
            display_phone_number: p.display_phone_number.clone(),
            verified_name: p.verified_name.clone(),
            quality_rating: p.quality_rating.clone(),
            quality_checked_at: p.quality_checked_at,
            quality_changed_at: p.quality_changed_at,
        }
    }
}

fn health_out(mode: DataMode, h: &WabaHealth, now: i64) -> HealthOut {
    HealthOut {
        state: assess(mode, h, now).as_str(),
        last_event_at: h.last_event_at,
        last_poll_at: h.last_poll_at,
        last_error: h.last_error.map(|HealthIssue { code, at }| IssueOut {
            code: code.as_str(),
            at,
        }),
        subscription: h
            .subscription
            .filter(|_| mode.receives_push())
            .map(|(status, at)| SubscriptionOut {
                status: status.as_str(),
                at,
            }),
    }
}

fn waba_out(mode: DataMode, w: &ConnectedWaba, now: i64) -> WabaOut {
    WabaOut {
        id: w.waba_id.clone(),
        name: w.name.clone(),
        currency: w.currency.clone(),
        phone_numbers: w.phone_numbers.iter().map(PhoneNumberOut::from).collect(),
        template_count: w.template_count,
        discovered_at: w.discovered_at,
        health: health_out(mode, &w.health, now),
    }
}

fn webhook_out(connection_id: &str, w: &WebhookSetup) -> WebhookOut {
    WebhookOut {
        path: format!("/webhooks/meta/{connection_id}"),
        app_id: w.app_id.clone(),
        configured_at: w.configured_at,
    }
}

impl ConnectionOut {
    /// `now` judges health (staleness).
    pub fn new(c: &ConnectionView, now: i64) -> Self {
        ConnectionOut {
            id: c.connection_id.clone(),
            data_mode: c.data_mode.as_str(),
            token_last4: c.token_hint.clone(),
            created_at: c.created_at,
            token_updated_at: c.token_updated_at,
            webhook: c.webhook.as_ref().map(|w| webhook_out(&c.connection_id, w)),
            wabas: c
                .wabas
                .iter()
                .map(|w| waba_out(c.data_mode, w, now))
                .collect(),
        }
    }
}

impl ConnectedOut {
    pub fn new(c: &Connected, now: i64) -> Self {
        ConnectedOut {
            connection: ConnectionOut::new(&c.connection, now),
            read_only: c.read_only,
        }
    }
}

impl WebhookEnabledOut {
    pub fn new(w: &WebhookEnabled, now: i64) -> Self {
        WebhookEnabledOut {
            connection: ConnectionOut::new(&w.connection, now),
            verify_token: w.verify_token.clone(),
        }
    }
}
