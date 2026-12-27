//! Meta App Connections as the Workspace manages them: Data Mode, the
//! system user token (Polling), and the WABAs, Phone Numbers and Templates
//! discovered with it.

/// How we get data for a WABA (ADR-0005).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataMode {
    /// We call Graph API with the user's system user token.
    Polling,
    /// Meta pushes events to `/webhooks/meta/{connection_id}`.
    Webhook,
    /// The user connected through Meta's one-click signup.
    TechProvider,
}

impl DataMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DataMode::Polling => "polling",
            DataMode::Webhook => "webhook",
            DataMode::TechProvider => "tech_provider",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "polling" => Some(DataMode::Polling),
            "webhook" => Some(DataMode::Webhook),
            "tech_provider" => Some(DataMode::TechProvider),
            _ => None,
        }
    }
}

/// A system user token as the user pasted it. No `Debug`, no `Display`:
/// it must never be logged. Only [`SystemUserToken::hint`] leaves the
/// backend.
pub struct SystemUserToken(String);

/// Shortest and longest token we accept (Meta tokens are ~200 chars).
const TOKEN_MIN: usize = 16;
const TOKEN_MAX: usize = 2048;

impl SystemUserToken {
    /// Trimmed, 16..=2048 visible ASCII characters, no spaces.
    pub fn parse(raw: &str) -> Option<Self> {
        let token = raw.trim();
        let ok = (TOKEN_MIN..=TOKEN_MAX).contains(&token.len())
            && token.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| SystemUserToken(token.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The last 4 characters, the only part ever shown again.
    pub fn hint(&self) -> String {
        token_hint(&self.0)
    }
}

/// Last 4 characters of a token.
pub fn token_hint(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

/// Meta object ids (WABA, Phone Number, Template) are numeric strings. We
/// keep them as strings and only check the charset, so an id can never
/// change the Graph API path it is put into.
pub fn is_meta_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// What a token may do, from Meta's token inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenScope {
    /// WABA ids Meta lists for the token (may be empty: Meta does not
    /// always list them; then the user names the WABA).
    pub waba_ids: Vec<String>,
    /// Has `whatsapp_business_management` (needed to read).
    pub can_read: bool,
    /// Has `whatsapp_business_messaging` (can send: not read-only).
    pub can_send: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneNumber {
    pub phone_number_id: String,
    pub display_phone_number: Option<String>,
    pub verified_name: Option<String>,
    /// `GREEN`, `YELLOW`, `RED`, `UNKNOWN`.
    pub quality_rating: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub template_id: String,
    pub name: String,
    pub language: Option<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    /// Meta's `correct_category` (Impending Reclassification while it
    /// differs from `category`).
    pub correct_category: Option<String>,
    pub previous_category: Option<String>,
    /// Meta's `components` array as JSON text (Template content).
    pub components: Option<String>,
}

/// A WABA as read from Meta, with its Phone Numbers and Templates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredWaba {
    pub waba_id: String,
    pub name: Option<String>,
    /// Meta's currency of the WABA (ISO 4217).
    pub currency: Option<String>,
    pub timezone_id: Option<String>,
    pub phone_numbers: Vec<PhoneNumber>,
    pub templates: Vec<Template>,
}

/// One connected WABA as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedWaba {
    pub waba_id: String,
    pub name: Option<String>,
    pub currency: Option<String>,
    pub timezone_id: Option<String>,
    pub phone_numbers: Vec<PhoneNumber>,
    pub template_count: u32,
    /// Unix seconds.
    pub discovered_at: i64,
}

/// A Meta App Connection as its Workspace sees it. Never holds a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionView {
    pub connection_id: String,
    pub workspace_id: String,
    pub data_mode: DataMode,
    /// Last 4 characters of the system user token, if one is stored.
    pub token_hint: Option<String>,
    pub created_at: i64,
    pub token_updated_at: Option<i64>,
    pub wabas: Vec<ConnectedWaba>,
}

/// More WABAs than this under one token: ask the user to name one
/// (keeps every connection change inside one storage transaction).
pub const MAX_WABAS_PER_CONNECTION: usize = 40;
