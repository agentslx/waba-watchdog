//! Channel routes (ticket 25), signed-in users (`AuthUser`).
//!
//! | route                                      | does                                          |
//! |--------------------------------------------|-----------------------------------------------|
//! | `GET /alerts/channels`                     | owner email first, then added Channels; `telegram.available`, `max` |
//! | `POST /alerts/channels`                    | add `{kind, name, locale?, alert_types?, email \| webhook_url \| telegram_link}` -> 201 |
//! | `PATCH /alerts/channels/{id}`              | change name, `locale` (null clears), `alert_types` (null = every type), target |
//! | `DELETE /alerts/channels/{id}`             | remove (not the owner email) -> 204           |
//! | `POST /alerts/channels/{id}/test`          | send a test message now -> `{status, retryable, reason}` |
//! | `POST /alerts/channels/{id}/signing-secret` | Action Webhook: new signing secret -> `{channel, signing_secret}` (old one stops at once) |
//! | `POST /alerts/channels/telegram/links`     | new Telegram link code + bot deep links -> 201 |
//! | `GET /alerts/channels/telegram/links/{code}` | `pending` \| `linked` (+ chat title)        |
//!
//! Flags `alerts` and `alert_channels` off -> 403 `feature_disabled` (after
//! auth); flag `action_webhook` off -> 403 `feature_disabled` for adding an
//! Action Webhook or rotating its secret (and its Deliveries are skipped).
//! Webhook URLs are never returned (masked: host + last 4); an Action
//! Webhook's signing secret only once, in the create / rotate answer
//! (`signing_secret`). Errors:
//! 400 `invalid_body`, `invalid_channel_name`, `invalid_locale`,
//! `invalid_alert_type`, `invalid_email`, `invalid_webhook_url`,
//! `invalid_channel`; 404 `channel_not_found`, `telegram_link_not_found`;
//! 409 `channel_limit_reached`, `channel_not_editable`,
//! `channel_not_removable`, `telegram_link_pending`; 429
//! `channel_test_cooldown`; 503 `telegram_unavailable`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::AuthUser;
use infra_runtime::http::{error_response as error, json_body};
use shared_entities::flag_catalog::{ACTION_WEBHOOK, ALERT_CHANNELS};

use crate::domain::entities::channel::{Address, ChannelKind, ChannelSettings, OWNER_EMAIL};
use crate::domain::entities::delivery::SendOutcome;
use crate::domain::entities::telegram_link::{LinkState, valid_code};
use crate::domain::usecases::manage_channels::{
    ChannelDeps, ChannelError, ChannelPatch, MAX_CHANNELS, TargetInput, TestDeps, create_channel,
    delete_channel, list_channels, rotate_signing_secret, send_test, update_channel,
};
use crate::presentation::channel_schemas::{
    ChannelJson, ChannelListJson, ChannelOneJson, CreateChannelBody, LinkCheckJson, LinkJson,
    PatchChannelBody, TelegramJson, TestJson,
};
use crate::presentation::lambda_handler::{AppState, alerts_workspace, internal};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/alerts/channels", get(list).post(create))
        .route(
            "/alerts/channels/{id}",
            axum::routing::patch(update).delete(remove),
        )
        .route("/alerts/channels/{id}/test", post(test))
        .route("/alerts/channels/{id}/signing-secret", post(rotate_secret))
        .route("/alerts/channels/telegram/links", post(start_link))
        .route("/alerts/channels/telegram/links/{code}", get(check_link))
}

impl AppState {
    fn channel_deps(&self) -> ChannelDeps<'_> {
        ChannelDeps {
            repo: self.channel_repo.as_ref(),
            urls: self.webhook_urls.as_ref(),
            telegram: self.telegram.as_ref(),
            secrets: self.secrets.as_ref(),
        }
    }
}

/// The caller's Workspace with both flags on.
async fn channels_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let ws = alerts_workspace(state, user_id).await?;
    if !state.flags.enabled(ALERT_CHANNELS, &ws).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok(ws)
}

fn valid_id(id: &str) -> bool {
    id == OWNER_EMAIL || (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn fail(e: ChannelError) -> Response {
    let status = match &e {
        ChannelError::Store(_) => return internal(e),
        ChannelError::NotFound | ChannelError::TelegramLinkNotFound => StatusCode::NOT_FOUND,
        ChannelError::LimitReached
        | ChannelError::NotEditable
        | ChannelError::NotRemovable
        | ChannelError::TelegramLinkPending => StatusCode::CONFLICT,
        ChannelError::TestCooldown => StatusCode::TOO_MANY_REQUESTS,
        ChannelError::TelegramUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::BAD_REQUEST,
    };
    error(status, e.code())
}

/// The owner's current address (shown as the owner email's target).
async fn owner_address(state: &AppState, ws: &str) -> Result<Option<String>, Response> {
    use crate::domain::entities::channel::Address;
    match state.channels.resolve(ws, OWNER_EMAIL).await {
        Ok(Some(r)) => Ok(match r.address {
            Address::Email { to } => Some(to),
            _ => None,
        }),
        Ok(None) => Ok(None),
        Err(e) => Err(internal(e)),
    }
}

/// The answer of create / update / rotate; `show_secret`: include the
/// Action Webhook signing secret (it was just made).
async fn one_of(state: &AppState, s: &ChannelSettings, show_secret: bool) -> Response {
    let channel = match json_of(state, s).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let signing_secret = match &s.address {
        Some(Address::ActionWebhook { signing_secret, .. }) if show_secret => {
            Some(signing_secret.clone())
        }
        _ => None,
    };
    Json(ChannelOneJson {
        channel,
        signing_secret,
    })
    .into_response()
}

async fn action_webhook_on(state: &AppState, ws: &str) -> Result<(), Response> {
    if state.flags.enabled(ACTION_WEBHOOK, ws).await {
        Ok(())
    } else {
        Err(error(StatusCode::FORBIDDEN, "feature_disabled"))
    }
}

async fn json_of(state: &AppState, s: &ChannelSettings) -> Result<ChannelJson, Response> {
    let owner = if s.channel.is_owner_email() {
        owner_address(state, &s.workspace_id).await?
    } else {
        None
    };
    Ok(ChannelJson::new(s, owner))
}

async fn list(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let all = match list_channels(state.channel_repo.as_ref(), &ws, true).await {
        Ok(all) => all,
        Err(e) => return internal(e),
    };
    let owner = match owner_address(&state, &ws).await {
        Ok(o) => o,
        Err(r) => return r,
    };
    Json(ChannelListJson {
        channels: all
            .iter()
            .map(|s| ChannelJson::new(s, owner.clone().filter(|_| s.channel.is_owner_email())))
            .collect(),
        telegram: TelegramJson {
            available: state.telegram.available(),
        },
        max: MAX_CHANNELS,
    })
    .into_response()
}

fn target(
    email: Option<String>,
    webhook_url: Option<String>,
    telegram_link: Option<String>,
) -> Result<Option<TargetInput>, Response> {
    match (email, webhook_url, telegram_link) {
        (None, None, None) => Ok(None),
        (Some(e), None, None) => Ok(Some(TargetInput::Email(e))),
        (None, Some(u), None) => Ok(Some(TargetInput::WebhookUrl(u))),
        (None, None, Some(c)) => Ok(Some(TargetInput::TelegramLink(c))),
        _ => Err(error(StatusCode::BAD_REQUEST, "invalid_channel")),
    }
}

async fn create(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    body: Result<Json<CreateChannelBody>, JsonRejection>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let b = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(kind) = ChannelKind::parse(&b.kind) else {
        return error(StatusCode::BAD_REQUEST, "invalid_channel");
    };
    if kind == ChannelKind::ActionWebhook
        && let Err(r) = action_webhook_on(&state, &ws).await
    {
        return r;
    }
    let target = match target(b.email, b.webhook_url, b.telegram_link) {
        Ok(t) => t,
        Err(r) => return r,
    };
    let patch = ChannelPatch {
        name: Some(b.name),
        locale: Some(b.locale),
        alert_types: Some(b.alert_types),
        target,
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let now = state.clock.now();
    match create_channel(&state.channel_deps(), &ws, kind, patch, &id, now).await {
        Ok(s) => {
            let mut res = one_of(&state, &s, true).await;
            if res.status() == StatusCode::OK {
                *res.status_mut() = StatusCode::CREATED;
            }
            res
        }
        Err(e) => fail(e),
    }
}

async fn update(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
    body: Result<Json<PatchChannelBody>, JsonRejection>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "channel_not_found");
    }
    let b = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let target = match target(b.email, b.webhook_url, b.telegram_link) {
        Ok(t) => t,
        Err(r) => return r,
    };
    let patch = ChannelPatch {
        name: b.name,
        locale: b.locale,
        alert_types: b.alert_types,
        target,
    };
    match update_channel(&state.channel_deps(), &ws, &id, patch, state.clock.now()).await {
        Ok(s) => one_of(&state, &s, false).await,
        Err(e) => fail(e),
    }
}

async fn remove(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "channel_not_found");
    }
    match delete_channel(state.channel_repo.as_ref(), &ws, &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => fail(e),
    }
}

async fn test(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "channel_not_found");
    }
    let name = match state.channel_repo.get(&ws, &id).await {
        Ok(Some(s)) if !s.item.name.is_empty() => s.item.name,
        Ok(_) => match owner_address(&state, &ws).await {
            Ok(o) => o.unwrap_or_default(),
            Err(r) => return r,
        },
        Err(e) => return internal(e),
    };
    let deps = TestDeps {
        repo: state.channel_repo.as_ref(),
        channels: state.channels.as_ref(),
        texts: state.texts.as_ref(),
        sender: state.sender.as_ref(),
    };
    match send_test(&deps, &ws, &id, &name, state.clock.now()).await {
        Ok(outcome) => Json(match outcome {
            SendOutcome::Delivered => TestJson {
                status: "delivered",
                retryable: false,
                reason: None,
            },
            SendOutcome::Retryable { reason, .. } => TestJson {
                status: "failed",
                retryable: true,
                reason: Some(reason),
            },
            SendOutcome::Permanent { reason } => TestJson {
                status: "failed",
                retryable: false,
                reason: Some(reason),
            },
        })
        .into_response(),
        Err(e) => fail(e),
    }
}

async fn rotate_secret(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if let Err(r) = action_webhook_on(&state, &ws).await {
        return r;
    }
    if !valid_id(&id) {
        return error(StatusCode::NOT_FOUND, "channel_not_found");
    }
    match rotate_signing_secret(&state.channel_deps(), &ws, &id, state.clock.now()).await {
        Ok(s) => one_of(&state, &s, true).await,
        Err(e) => fail(e),
    }
}

async fn start_link(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !state.telegram.available() {
        return fail(ChannelError::TelegramUnavailable);
    }
    match state.telegram.start(&ws, state.clock.now()).await {
        Ok(link) => (
            StatusCode::CREATED,
            Json(LinkJson {
                code: link.code,
                chat_url: link.chat_url,
                group_url: link.group_url,
                expires_at: link.expires_at,
            }),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn check_link(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(code): Path<String>,
) -> Response {
    let ws = match channels_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    if !state.telegram.available() {
        return fail(ChannelError::TelegramUnavailable);
    }
    if !valid_code(&code) {
        return fail(ChannelError::TelegramLinkNotFound);
    }
    match state.telegram.check(&ws, &code, state.clock.now()).await {
        Ok(LinkState::Pending) => Json(LinkCheckJson {
            status: "pending",
            chat_title: None,
        })
        .into_response(),
        Ok(LinkState::Linked { chat_title, .. }) => Json(LinkCheckJson {
            status: "linked",
            chat_title: Some(chat_title),
        })
        .into_response(),
        Ok(LinkState::NotFound) => fail(ChannelError::TelegramLinkNotFound),
        Err(e) => internal(e),
    }
}
