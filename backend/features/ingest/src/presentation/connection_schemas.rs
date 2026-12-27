//! Wire types of `/connections`. Tokens go in, never out: responses carry
//! `token_last4` only. Error bodies are `{"code": "<snake_case>"}`.

use serde::{Deserialize, Serialize};

use crate::domain::entities::connection::{ConnectedWaba, ConnectionView, PhoneNumber};
use crate::domain::usecases::manage_connections::Connected;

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
    pub wabas: Vec<WabaOut>,
}

#[derive(Serialize)]
pub struct WabaOut {
    pub id: String,
    pub name: Option<String>,
    pub currency: Option<String>,
    pub phone_numbers: Vec<PhoneNumberOut>,
    pub template_count: u32,
    pub discovered_at: i64,
}

#[derive(Serialize)]
pub struct PhoneNumberOut {
    pub id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    pub quality_rating: Option<String>,
}

impl From<&PhoneNumber> for PhoneNumberOut {
    fn from(p: &PhoneNumber) -> Self {
        PhoneNumberOut {
            id: p.phone_number_id.clone(),
            display_phone_number: p.display_phone_number.clone(),
            verified_name: p.verified_name.clone(),
            quality_rating: p.quality_rating.clone(),
        }
    }
}

impl From<&ConnectedWaba> for WabaOut {
    fn from(w: &ConnectedWaba) -> Self {
        WabaOut {
            id: w.waba_id.clone(),
            name: w.name.clone(),
            currency: w.currency.clone(),
            phone_numbers: w.phone_numbers.iter().map(PhoneNumberOut::from).collect(),
            template_count: w.template_count,
            discovered_at: w.discovered_at,
        }
    }
}

impl From<&ConnectionView> for ConnectionOut {
    fn from(c: &ConnectionView) -> Self {
        ConnectionOut {
            id: c.connection_id.clone(),
            data_mode: c.data_mode.as_str(),
            token_last4: c.token_hint.clone(),
            created_at: c.created_at,
            token_updated_at: c.token_updated_at,
            wabas: c.wabas.iter().map(WabaOut::from).collect(),
        }
    }
}

impl From<&Connected> for ConnectedOut {
    fn from(c: &Connected) -> Self {
        ConnectedOut {
            connection: ConnectionOut::from(&c.connection),
            read_only: c.read_only,
        }
    }
}
