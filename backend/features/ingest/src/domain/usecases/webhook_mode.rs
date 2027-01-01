//! Webhook Data Mode for direct Cloud API users: switch a connection to
//! Webhook mode with the App ID + App Secret of their own Meta app, get the
//! webhook URL and a verify token (shown once), and let us subscribe the
//! app to each WABA (`subscribed_apps`) when Meta permits it; otherwise the
//! recorded status tells the app which guidance to show. Owners only. The
//! system user token stays: it keeps the Safety Poll running.

use crate::domain::entities::connection::{
    AppSecret, ConnectionView, DataMode, SystemUserToken, is_meta_id,
};
use crate::domain::entities::connection_health::{HealthScope, Signal, SubscriptionStatus};
use crate::domain::repositories::GraphError;
use crate::domain::usecases::manage_connections::{
    ConnectionError, Ports, managed_workspace, note,
};

pub struct WebhookRequest {
    pub app_id: String,
    /// As pasted by the user.
    pub app_secret: String,
}

/// Answer of a webhook setup. `verify_token` is never stored in plain
/// text and never shown again.
pub struct WebhookEnabled {
    pub connection: ConnectionView,
    pub verify_token: String,
}

/// Subscription status from the token's app and Meta's answer to
/// `subscribed_apps` (`None` = not called).
pub fn subscription_status(
    token_app_id: Option<&str>,
    app_id: &str,
    answer: Option<Result<(), GraphError>>,
) -> SubscriptionStatus {
    if token_app_id.is_some_and(|t| t != app_id) {
        return SubscriptionStatus::TokenFromOtherApp;
    }
    match answer {
        Some(Ok(())) => SubscriptionStatus::Subscribed,
        Some(Err(GraphError::NoAccess)) => SubscriptionStatus::NotPermitted,
        Some(Err(GraphError::InvalidToken)) => SubscriptionStatus::TokenRejected,
        Some(Err(
            GraphError::RateLimited { .. } | GraphError::Unavailable(_) | GraphError::InvalidCode,
        ))
        | None => SubscriptionStatus::Failed,
    }
}

/// The Workspace's connection, or `NotFound`.
pub(crate) async fn connection_of(
    ports: &Ports<'_>,
    workspace_id: &str,
    connection_id: &str,
) -> Result<ConnectionView, ConnectionError> {
    ports
        .connections
        .find_in_workspace(workspace_id, connection_id)
        .await?
        .ok_or(ConnectionError::NotFound)
}

/// Tries `subscribed_apps` for every WABA of the connection and records
/// the status per WABA. Never fails: problems become statuses.
pub(crate) async fn subscribe_all(
    ports: &Ports<'_>,
    connection: &ConnectionView,
    token: Option<&SystemUserToken>,
    app_id: &str,
    now: i64,
) {
    let token_app = match token {
        Some(t) => match ports.graph.inspect_token(t).await {
            Ok(scope) => Ok(scope.app_id),
            Err(GraphError::InvalidToken) => Err(SubscriptionStatus::TokenRejected),
            // Unknown app: still try, Meta decides.
            Err(_) => Ok(None),
        },
        None => Err(SubscriptionStatus::TokenRejected),
    };
    for waba in &connection.wabas {
        let status = match (&token_app, token) {
            (Ok(token_app), Some(t)) => {
                let answer = if token_app.as_deref().is_some_and(|a| a != app_id) {
                    None
                } else {
                    Some(ports.graph.subscribe_app(t, &waba.waba_id).await)
                };
                subscription_status(token_app.as_deref(), app_id, answer)
            }
            (Err(status), _) => *status,
            (Ok(_), None) => SubscriptionStatus::TokenRejected,
        };
        if status != SubscriptionStatus::Subscribed {
            tracing::info!(status = status.as_str(), "webhook subscription not done");
        }
        note(
            ports.health,
            &connection.connection_id,
            HealthScope::Waba(waba.waba_id.clone()),
            Signal::Subscription { status, at: now },
        )
        .await;
    }
}

/// Switches the connection to Webhook mode, or re-keys it when it already
/// is (new App Secret, new verify token). The App Secret is checked with
/// Meta before anything is saved.
pub async fn enable_webhook(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    request: WebhookRequest,
    now: i64,
) -> Result<WebhookEnabled, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let current = connection_of(ports, &workspace_id, connection_id).await?;
    if current.data_mode == DataMode::TechProvider {
        return Err(ConnectionError::TechProviderConnection);
    }
    let app_id = request.app_id.trim();
    if !is_meta_id(app_id) {
        return Err(ConnectionError::AppIdInvalid);
    }
    let secret = AppSecret::parse(&request.app_secret).ok_or(ConnectionError::AppSecretInvalid)?;
    match ports.graph.check_app_secret(app_id, &secret).await {
        Ok(()) => {}
        Err(GraphError::InvalidToken | GraphError::NoAccess) => {
            return Err(ConnectionError::AppSecretInvalid);
        }
        Err(e) => return Err(e.into()),
    }
    let verify_token = ports
        .connections
        .enable_webhook(&workspace_id, connection_id, app_id, &secret, now)
        .await?;
    let token = ports
        .connections
        .token(&workspace_id, connection_id)
        .await?;
    subscribe_all(ports, &current, token.as_ref(), app_id, now).await;
    Ok(WebhookEnabled {
        connection: connection_of(ports, &workspace_id, connection_id).await?,
        verify_token,
    })
}

/// Tries the `subscribed_apps` call again (after the user fixed a
/// permission or rotated the token).
pub async fn retry_subscription(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    now: i64,
) -> Result<ConnectionView, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let current = connection_of(ports, &workspace_id, connection_id).await?;
    let app_id = current
        .webhook
        .as_ref()
        .ok_or(ConnectionError::WebhookNotEnabled)?
        .app_id
        .clone()
        .unwrap_or_default();
    let token = ports
        .connections
        .token(&workspace_id, connection_id)
        .await?;
    subscribe_all(ports, &current, token.as_ref(), &app_id, now).await;
    connection_of(ports, &workspace_id, connection_id).await
}

/// A fresh verify token (the old one stops working at once).
pub async fn new_verify_token(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    now: i64,
) -> Result<WebhookEnabled, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let current = connection_of(ports, &workspace_id, connection_id).await?;
    if current.webhook.is_none() {
        return Err(ConnectionError::WebhookNotEnabled);
    }
    let verify_token = ports
        .connections
        .rotate_verify_token(&workspace_id, connection_id, now)
        .await?;
    Ok(WebhookEnabled {
        connection: connection_of(ports, &workspace_id, connection_id).await?,
        verify_token,
    })
}

/// Back to Polling mode. Webhooks to the URL are refused from now on; the
/// app stays subscribed on Meta's side (we do not unsubscribe it). The
/// `pricing_analytics` poll watermark of every WABA moves to
/// floor_half_hour(`now`) in the same transaction, so the first spend poll
/// does not re-price what webhooks already billed today.
pub async fn disable_webhook(
    ports: &Ports<'_>,
    user_id: &str,
    connection_id: &str,
    now: i64,
) -> Result<ConnectionView, ConnectionError> {
    let workspace_id = managed_workspace(ports, user_id).await?;
    let current = connection_of(ports, &workspace_id, connection_id).await?;
    if current.webhook.is_none() {
        return Err(ConnectionError::WebhookNotEnabled);
    }
    ports
        .connections
        .disable_webhook(&workspace_id, connection_id, now)
        .await?;
    connection_of(ports, &workspace_id, connection_id).await
}
