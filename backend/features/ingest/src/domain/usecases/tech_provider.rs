//! Tech Provider Data Mode (Meta Embedded Signup): the app runs Meta's
//! signup with the product's app and sends us the authorization code plus
//! the WABA id from Meta's session info. We exchange the code for a business
//! token (never returned, stored sealed), check that the token was issued to
//! the product's app and covers the WABA (the browser's WABA id is not
//! trusted alone), claim and discover the WABA, and subscribe the product's
//! app to its webhooks. Owners only. The token also keeps the Safety Poll
//! and the pollers running, as in the other Data Modes.

use crate::domain::entities::connection::{ConnectionView, DataMode, DiscoveredWaba, is_meta_id};
use crate::domain::entities::connection_health::{HealthScope, Signal};
use crate::domain::entities::tech_provider::{ProductApp, SignupCode};
use crate::domain::repositories::{ClaimError, GraphError};
use crate::domain::usecases::manage_connections::{
    ConnectionError, Ports, after_discovery, managed_workspace, note,
};
use crate::domain::usecases::webhook_mode::{connection_of, subscribe_all};

pub struct SignupRequest {
    /// Authorization code from `FB.login` (`response_type: code`).
    pub code: String,
    /// WABA id from Meta's session info message (`WA_EMBEDDED_SIGNUP`).
    pub waba_id: String,
}

/// Connects the WABA the user just shared through Embedded Signup.
pub async fn connect_tech_provider(
    ports: &Ports<'_>,
    app: Option<&ProductApp>,
    user_id: &str,
    request: SignupRequest,
    now: i64,
) -> Result<ConnectionView, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let app = app.ok_or(ConnectionError::TechProviderUnavailable)?;
    let waba_id = request.waba_id.trim();
    if !is_meta_id(waba_id) {
        return Err(ConnectionError::WabaNotAccessible);
    }
    let code = SignupCode::parse(&request.code).ok_or(ConnectionError::SignupCodeInvalid)?;

    // Cheap uniqueness check first (precise error, code not spent); the
    // claim in `create_tech_provider` is the atomic guard.
    match ports.connections.waba_owner(waba_id).await? {
        Some(owner) if owner == workspace_id => {
            return Err(ConnectionError::WabaAlreadyInWorkspace);
        }
        Some(_) => return Err(ConnectionError::WabaAlreadyConnected),
        None => {}
    }

    let token = match ports.graph.exchange_code(app, &code).await {
        Ok(token) => token,
        Err(GraphError::InvalidToken) => {
            // Our App Secret is wrong: an operator problem, not the user's.
            tracing::error!("Meta refused the product App Secret on the code exchange");
            return Err(ConnectionError::TechProviderUnavailable);
        }
        Err(e) => return Err(e.into()),
    };

    let scope = ports.graph.inspect_token(&token).await?;
    if scope.app_id.as_deref().is_some_and(|a| a != app.app_id) {
        return Err(ConnectionError::TokenInvalid);
    }
    if !scope.can_read {
        return Err(ConnectionError::TokenMissingScope);
    }
    if !scope.waba_ids.is_empty() && !scope.waba_ids.iter().any(|w| w == waba_id) {
        return Err(ConnectionError::WabaNotAccessible);
    }

    let waba: DiscoveredWaba = ports.graph.discover_waba(&token, waba_id).await?;
    let connection = ports
        .connections
        .create_tech_provider(
            &workspace_id,
            &app.app_id,
            &token,
            std::slice::from_ref(&waba),
            now,
        )
        .await
        .map_err(|e| match e {
            ClaimError::WabaTaken => ConnectionError::WabaAlreadyConnected,
            ClaimError::Repository(e) => ConnectionError::Repository(e),
        })?;
    let connection_id = connection.connection_id.clone();

    note(
        ports.health,
        &connection_id,
        HealthScope::Waba(waba.waba_id.clone()),
        Signal::Poll { at: now },
    )
    .await;
    subscribe_all(ports, &connection, Some(&token), &app.app_id, now).await;

    // Best effort, as in Polling mode.
    if let Some(currency) = waba.currency.as_deref()
        && let Err(e) = ports
            .suggestions
            .suggest(&workspace_id, &connection_id, currency, now)
            .await
    {
        tracing::warn!(error = %e, "currency suggestion not published");
    }
    after_discovery(
        ports,
        &workspace_id,
        &connection_id,
        std::slice::from_ref(&waba),
        now,
    )
    .await;

    connection_of(ports, &workspace_id, &connection_id).await
}

/// Tries `subscribed_apps` again for every WABA of a Tech Provider
/// connection (after the user fixed a permission in Meta).
pub async fn retry_tech_provider_subscription(
    ports: &Ports<'_>,
    app: Option<&ProductApp>,
    user_id: &str,
    connection_id: &str,
    now: i64,
) -> Result<ConnectionView, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let app = app.ok_or(ConnectionError::TechProviderUnavailable)?;
    let current = connection_of(ports, &workspace_id, connection_id).await?;
    if current.data_mode != DataMode::TechProvider {
        return Err(ConnectionError::TechProviderConnection);
    }
    let token = ports
        .connections
        .token(&workspace_id, connection_id)
        .await?;
    subscribe_all(ports, &current, token.as_ref(), &app.app_id, now).await;
    connection_of(ports, &workspace_id, connection_id).await
}
