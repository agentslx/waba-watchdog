//! Meta App Connections in Polling mode: connect (validate the token
//! against the WABA, claim the WABAs, discover Phone Numbers and
//! Templates), list, rotate the token, remove. Only Workspace owners.

use crate::domain::entities::connection::{
    ConnectionView, DataMode, DiscoveredWaba, MAX_WABAS_PER_CONNECTION, SystemUserToken,
    TokenScope, is_meta_id,
};
use crate::domain::entities::connection_health::{HealthScope, Signal};
use crate::domain::entities::observation_scope::ObservationScope;
use crate::domain::repositories::{
    BandCountryReports, ClaimError, ConnectionAdmin, CurrencySuggestions, FeatureFlags, GraphError,
    HealthRecorder, Memberships, MetaGraph, ObservationPublisher, ObservationRepository,
    RepositoryError,
};
use crate::domain::usecases::poll_templates::record_templates;
use crate::domain::usecases::report_band_countries::report_band_countries;
use shared_entities::flag_catalog::TEMPLATE_MONITORING;

pub struct Ports<'a> {
    pub memberships: &'a dyn Memberships,
    pub connections: &'a dyn ConnectionAdmin,
    pub graph: &'a dyn MetaGraph,
    pub suggestions: &'a dyn CurrencySuggestions,
    /// Discovered Templates go to `templates` as Observations.
    pub observations: &'a dyn ObservationRepository,
    pub publisher: &'a dyn ObservationPublisher,
    pub flags: &'a dyn FeatureFlags,
    pub health: &'a dyn HealthRecorder,
    /// Countries of the monitored Phone Numbers, to `billing`.
    pub band_countries: &'a dyn BandCountryReports,
}

/// Best effort, after a connect: tells `billing` the Phone Number countries
/// (Regional Band) and makes the Templates just read `templates`' first
/// state (a failure is caught up by the next report or poll). Every Data
/// Mode that discovers WABAs calls it.
pub(crate) async fn after_discovery(
    ports: &Ports<'_>,
    workspace_id: &str,
    connection_id: &str,
    wabas: &[DiscoveredWaba],
    now: i64,
) {
    report_band_countries(ports.connections, ports.band_countries, workspace_id, now).await;

    if !ports.flags.enabled(TEMPLATE_MONITORING, workspace_id).await {
        return;
    }
    let scope = ObservationScope {
        workspace_id: workspace_id.to_owned(),
        connection_id: connection_id.to_owned(),
        received_at: now,
    };
    for waba in wabas {
        if let Err(e) = record_templates(
            &scope,
            &waba.waba_id,
            &waba.templates,
            ports.observations,
            ports.publisher,
        )
        .await
        {
            tracing::warn!(error = %e, "discovered Templates not published");
        }
    }
}

/// Records a health signal, best effort (a failure is logged only).
pub async fn note(
    health: &dyn HealthRecorder,
    connection_id: &str,
    scope: HealthScope,
    signal: Signal,
) {
    if let Err(e) = health.record(connection_id, &scope, signal).await {
        tracing::warn!(error = %e, "connection health not recorded");
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectionError {
    /// The user has no Workspace yet (Profile not provisioned).
    #[error("no workspace")]
    WorkspaceRequired,
    #[error("member may not manage connections")]
    Forbidden,
    /// Malformed, or Meta rejects it (invalid, expired, revoked).
    #[error("token invalid")]
    TokenInvalid,
    /// The token lacks `whatsapp_business_management`.
    #[error("token lacks the management scope")]
    TokenMissingScope,
    /// Meta lists no WABA for the token; the user must name one.
    #[error("waba id required")]
    WabaIdRequired,
    #[error("token cannot read the WABA")]
    WabaNotAccessible,
    #[error("too many WABAs under one token")]
    TooManyWabas,
    #[error("WABA connected to another Workspace")]
    WabaAlreadyConnected,
    #[error("WABA already connected in this Workspace")]
    WabaAlreadyInWorkspace,
    #[error("connection not found")]
    NotFound,
    /// Not a Meta app id (digits only).
    #[error("app id invalid")]
    AppIdInvalid,
    /// Malformed, or Meta says it is not this app's secret.
    #[error("app secret invalid")]
    AppSecretInvalid,
    /// The connection is not in Webhook mode.
    #[error("webhook not enabled")]
    WebhookNotEnabled,
    /// Embedded Signup code malformed, used, expired or of another app.
    #[error("signup code invalid")]
    SignupCodeInvalid,
    /// The product's Meta app is not configured (Tech Provider off).
    #[error("tech provider unavailable")]
    TechProviderUnavailable,
    /// The route does not apply to a Tech Provider connection (its token
    /// and webhooks come from Embedded Signup and the product's app), or
    /// only applies to one.
    #[error("tech provider connection")]
    TechProviderConnection,

    #[error("rate limited by Meta")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("Meta unavailable: {0}")]
    MetaUnavailable(String),
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

impl From<GraphError> for ConnectionError {
    fn from(e: GraphError) -> Self {
        match e {
            GraphError::InvalidToken => ConnectionError::TokenInvalid,
            GraphError::NoAccess => ConnectionError::WabaNotAccessible,
            GraphError::RateLimited { retry_after_secs } => {
                ConnectionError::RateLimited { retry_after_secs }
            }
            GraphError::Unavailable(m) => ConnectionError::MetaUnavailable(m),
            GraphError::InvalidCode => ConnectionError::SignupCodeInvalid,
        }
    }
}

/// A connection plus whether its token is read-only (no messaging scope).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connected {
    pub connection: ConnectionView,
    pub read_only: bool,
}

pub struct ConnectRequest {
    /// As pasted by the user.
    pub system_user_token: String,
    /// Needed only when Meta lists no WABA for the token.
    pub waba_id: Option<String>,
}

/// The Workspace the caller manages.
pub(crate) async fn managed_workspace(
    ports: &Ports<'_>,
    user_id: &str,
) -> Result<String, ConnectionError> {
    let m = ports
        .memberships
        .of_user(user_id)
        .await?
        .ok_or(ConnectionError::WorkspaceRequired)?;
    if !m.can_manage {
        return Err(ConnectionError::Forbidden);
    }
    Ok(m.workspace_id)
}

/// Token format, validity and the read scope.
async fn inspect(
    ports: &Ports<'_>,
    raw: &str,
) -> Result<(SystemUserToken, TokenScope), ConnectionError> {
    let token = SystemUserToken::parse(raw).ok_or(ConnectionError::TokenInvalid)?;
    let scope = ports.graph.inspect_token(&token).await?;
    if !scope.can_read {
        return Err(ConnectionError::TokenMissingScope);
    }
    Ok((token, scope))
}

/// WABAs to connect: the one named (it must be among the listed ones when
/// Meta lists any), else every listed one.
fn target_wabas(scope: &TokenScope, named: Option<&str>) -> Result<Vec<String>, ConnectionError> {
    let mut ids = match named.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            let listed = scope.waba_ids.is_empty() || scope.waba_ids.iter().any(|w| w == id);
            if !is_meta_id(id) || !listed {
                return Err(ConnectionError::WabaNotAccessible);
            }
            vec![id.to_owned()]
        }
        None if scope.waba_ids.is_empty() => return Err(ConnectionError::WabaIdRequired),
        None => scope.waba_ids.clone(),
    };
    ids.retain(|id| is_meta_id(id));
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err(ConnectionError::WabaIdRequired);
    }
    if ids.len() > MAX_WABAS_PER_CONNECTION {
        return Err(ConnectionError::TooManyWabas);
    }
    Ok(ids)
}

pub async fn connect_polling(
    ports: &Ports<'_>,
    user_id: &str,
    request: ConnectRequest,
    now: i64,
) -> Result<Connected, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let (token, scope) = inspect(ports, &request.system_user_token).await?;
    let waba_ids = target_wabas(&scope, request.waba_id.as_deref())?;

    // Cheap uniqueness check first, for a precise error; the claim in
    // `create_polling` is the atomic guard.
    for waba_id in &waba_ids {
        match ports.connections.waba_owner(waba_id).await? {
            Some(owner) if owner == workspace_id => {
                return Err(ConnectionError::WabaAlreadyInWorkspace);
            }
            Some(_) => return Err(ConnectionError::WabaAlreadyConnected),
            None => {}
        }
    }

    let mut wabas: Vec<DiscoveredWaba> = Vec::with_capacity(waba_ids.len());
    for waba_id in &waba_ids {
        wabas.push(ports.graph.discover_waba(&token, waba_id).await?);
    }

    let connection = ports
        .connections
        .create_polling(&workspace_id, &token, &wabas, now)
        .await
        .map_err(|e| match e {
            ClaimError::WabaTaken => ConnectionError::WabaAlreadyConnected,
            ClaimError::Repository(e) => ConnectionError::Repository(e),
        })?;

    for waba in &connection.wabas {
        note(
            ports.health,
            &connection.connection_id,
            HealthScope::Waba(waba.waba_id.clone()),
            Signal::Poll { at: now },
        )
        .await;
    }
    // Read back so the answer carries the recorded health.
    let connection = ports
        .connections
        .find_in_workspace(&workspace_id, &connection.connection_id)
        .await?
        .unwrap_or(connection);

    // Best effort: `workspace` keeps a currency the user chose anyway, and
    // the onboarding wizard preselects this currency itself.
    if let Some(currency) = wabas.iter().find_map(|w| w.currency.as_deref())
        && let Err(e) = ports
            .suggestions
            .suggest(&workspace_id, &connection.connection_id, currency, now)
            .await
    {
        tracing::warn!(error = %e, "currency suggestion not published");
    }
    after_discovery(ports, &workspace_id, &connection.connection_id, &wabas, now).await;

    Ok(Connected {
        connection,
        read_only: !scope.can_send,
    })
}

pub async fn list_connections(
    ports: &Ports<'_>,
    user_id: &str,
) -> Result<Vec<ConnectionView>, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    Ok(ports.connections.list(&workspace_id).await?)
}

/// New token for an existing connection: valid, with the read scope, and
/// able to read every WABA of the connection.
pub async fn rotate_token(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    raw_token: &str,
    now: i64,
) -> Result<Connected, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let current = ports
        .connections
        .find_in_workspace(&workspace_id, connection_id)
        .await?
        .ok_or(ConnectionError::NotFound)?;
    if current.data_mode == DataMode::TechProvider {
        return Err(ConnectionError::TechProviderConnection);
    }
    let (token, scope) = inspect(ports, raw_token).await?;
    for waba in &current.wabas {
        ports.graph.check_waba(&token, &waba.waba_id).await?;
    }
    for waba in &current.wabas {
        let scope = HealthScope::Waba(waba.waba_id.clone());
        note(ports.health, connection_id, scope, Signal::Poll { at: now }).await;
    }
    ports
        .connections
        .replace_token(&workspace_id, connection_id, &token, now)
        .await?;
    let connection = ports
        .connections
        .find_in_workspace(&workspace_id, connection_id)
        .await?
        .ok_or(ConnectionError::NotFound)?;
    Ok(Connected {
        connection,
        read_only: !scope.can_send,
    })
}

pub async fn remove_connection(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    now: i64,
) -> Result<(), ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    ports
        .connections
        .find_in_workspace(&workspace_id, connection_id)
        .await?
        .ok_or(ConnectionError::NotFound)?;
    ports
        .connections
        .remove(&workspace_id, connection_id)
        .await?;
    report_band_countries(ports.connections, ports.band_countries, &workspace_id, now).await;
    Ok(())
}
