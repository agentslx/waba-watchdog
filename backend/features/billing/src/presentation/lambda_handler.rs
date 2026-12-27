//! HTTP routes of the `billing` Lambda. Handlers only translate HTTP <->
//! use case input/output.
//!
//! | route                                      | auth      | does                                         |
//! |--------------------------------------------|-----------|----------------------------------------------|
//! | `GET /billing`                             | user      | caller's Plan, trial, Entitlements, usage, Regional Band |
//! | `POST /billing/checkout`                   | user      | Paddle.js checkout data for a Plan (Discount Code or founding offer) |
//! | `POST /billing/subscription`               | user      | change Plan/cycle/WABAs of a live Subscription |
//! | `POST /billing/portal`                     | user      | Paddle customer portal URL                   |
//! | `POST /billing/webhooks/paddle`            | signature | Paddle webhooks (`Paddle-Signature`)         |
//!
//! User routes resolve the caller's Workspace through the `workspace` API
//! and start the trial on first read if `workspace.created` has not arrived
//! yet. Other domains keep a copy from `entitlements.changed`.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::{AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_health::{HealthCounters, counters};
use serde::de::DeserializeOwned;

use crate::domain::entities::discount::RedeemError;
use crate::domain::entities::plan_state::PlanState;
use crate::domain::entities::regional_band::Band;
use crate::domain::repositories::{
    BandCountriesRepository, CheckoutBinding, DirectoryError, DiscountRepository,
    EntitlementsPublisher, FoundingRepository, PaymentError, PaymentGateway, PlanStateRepository,
    ProcessedEvents, StorageError, UsageRepository, WorkspaceDirectory,
};
use crate::domain::usecases::change_plan::{ChangeError, PlanChange, change_plan};
use crate::domain::usecases::checkout::{CheckoutInput, OrderError, start_checkout};
use crate::domain::usecases::current_plan::current_plan;
use crate::domain::usecases::customer_portal::{PortalError, customer_portal};
use crate::domain::usecases::handle_payment_event::{PaymentPorts, handle_payment_event};
use crate::domain::usecases::price_band::workspace_band;
use crate::domain::usecases::start_trial::{Announce, start_trial};
use crate::presentation::schemas::{
    ChangePlanBody, CheckoutBody, CheckoutResponse, PlanResponse, PortalResponse, WebhookAck,
};

/// Paddle webhook signature header.
pub const PADDLE_SIGNATURE_HEADER: &str = "paddle-signature";

/// App locales (path prefix of the success URL); others fall back to `en`.
const APP_LOCALES: [&str; 6] = ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"];

#[derive(Clone)]
pub struct AppState {
    pub plans: Arc<dyn PlanStateRepository>,
    /// Countries of each Workspace's monitored Phone Numbers.
    pub band_countries: Arc<dyn BandCountriesRepository>,
    /// Regional Bands with complete provider prices (A always).
    pub bands: Arc<[Band]>,
    pub usage: Arc<dyn UsageRepository>,
    pub publisher: Arc<dyn EntitlementsPublisher>,
    pub directory: Arc<dyn WorkspaceDirectory>,
    pub payments: Arc<dyn PaymentGateway>,
    pub processed: Arc<dyn ProcessedEvents>,
    /// Local copy of Discount Codes (admin list).
    pub discounts: Arc<dyn DiscountRepository>,
    pub founding: Arc<dyn FoundingRepository>,
    pub verifier: SharedVerifier,
    pub clock: SharedClock,
    pub binding: Arc<dyn CheckoutBinding>,
    /// App origin for the checkout success URL.
    pub app_url: Arc<str>,
    /// System health counters (admin `/health`).
    pub health: HealthCounters,
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/billing", get(get_billing))
        .route("/billing/checkout", post(post_checkout))
        .route("/billing/subscription", post(post_change_plan))
        .route("/billing/portal", post(post_portal))
        .route("/billing/webhooks/paddle", post(post_paddle_webhook))
        .with_state(state)
}

use infra_runtime::http::error_response as error;

fn internal_error(e: StorageError) -> Response {
    tracing::error!(error = %e, "billing storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

pub(crate) fn payment_error(e: PaymentError) -> Response {
    match e {
        PaymentError::Conflict(m) => {
            tracing::warn!(error = %m, "payment provider conflict");
            error(StatusCode::CONFLICT, "conflict")
        }
        PaymentError::Invalid(m) => {
            tracing::warn!(error = %m, "payment request refused");
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_plan")
        }
        PaymentError::NotFound => error(StatusCode::NOT_FOUND, "no_subscription"),
        PaymentError::InvalidSignature | PaymentError::Malformed(_) => {
            error(StatusCode::BAD_REQUEST, "invalid_body")
        }
        PaymentError::Unavailable(m) => {
            tracing::error!(error = %m, "payment provider unavailable");
            error(StatusCode::SERVICE_UNAVAILABLE, "payments_unavailable")
        }
    }
}

fn order_error(e: OrderError) -> Response {
    match e {
        OrderError::InvalidPlan => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_plan"),
        OrderError::InvalidQuantity => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_quantity"),
        OrderError::CycleNotOffered => error(StatusCode::UNPROCESSABLE_ENTITY, "cycle_not_offered"),
        OrderError::SubscriptionExists => error(StatusCode::CONFLICT, "subscription_exists"),
        OrderError::Discount(e) => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            match e {
                RedeemError::Invalid => "discount_code_invalid",
                RedeemError::Expired => "discount_code_expired",
                RedeemError::UsedUp => "discount_code_used_up",
                RedeemError::NotApplicable => "discount_code_not_applicable",
            },
        ),
        OrderError::Payment(e) => payment_error(e),
        OrderError::Storage(e) => internal_error(e),
    }
}

fn json_body<T: DeserializeOwned>(body: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(body).map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_body"))
}

/// The caller's Regional Band (server-side; the client never sends it).
async fn band_of(state: &AppState, workspace_id: &str) -> Result<Band, Response> {
    workspace_band(workspace_id, state.band_countries.as_ref(), &state.bands)
        .await
        .map_err(internal_error)
}

async fn summary(state: &AppState, plan: &PlanState) -> Response {
    let band = match band_of(state, &plan.workspace_id).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    match current_plan(
        plan,
        state.usage.as_ref(),
        state.founding.as_ref(),
        state.clock.now(),
    )
    .await
    {
        Ok(s) => Json(PlanResponse::new(s, band)).into_response(),
        Err(e) => internal_error(e),
    }
}

/// The caller's Plan state (starting the trial on first sight).
async fn caller_plan(state: &AppState, headers: &HeaderMap) -> Result<PlanState, Response> {
    // The caller.s token, forwarded to the workspace API (same rule as
    // `AuthUser`: `X-Client-Authorization` behind the edge).
    let token = infra_auth::bearer_token(headers)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "unauthorized"))?;
    let caller = match state.directory.caller_workspace(token).await {
        Ok(c) => c,
        Err(DirectoryError::Refused { status, code }) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::FORBIDDEN);
            return Err(error(status, &code));
        }
        Err(DirectoryError::Unavailable(e)) => {
            tracing::error!(error = %e, "workspace API unavailable");
            return Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "billing_unavailable",
            ));
        }
    };
    match state.plans.get(&caller.workspace_id).await {
        Ok(Some(p)) => Ok(p),
        Ok(None) => start_trial(
            &caller.workspace_id,
            caller.created_at,
            state.plans.as_ref(),
            state.publisher.as_ref(),
            Announce::IfCreated,
        )
        .await
        .map_err(internal_error),
        Err(e) => Err(internal_error(e)),
    }
}

async fn get_billing(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
) -> Response {
    match caller_plan(&state, &headers).await {
        Ok(plan) => summary(&state, &plan).await,
        Err(r) => r,
    }
}

async fn post_checkout(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body: CheckoutBody = match json_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let plan = match caller_plan(&state, &headers).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let locale = APP_LOCALES
        .into_iter()
        .find(|l| *l == body.locale)
        .unwrap_or("en");
    let band = match band_of(&state, &plan.workspace_id).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let input = CheckoutInput {
        plan: body.plan,
        cycle: body.cycle,
        band,
        wabas: body.wabas,
        email: user.email.clone(),
        discount_code: body.discount_code.filter(|c| !c.trim().is_empty()),
        locale: locale.to_owned(),
        success_url: format!("{}/{locale}/plan/?checkout=success", state.app_url),
    };
    let result = start_checkout(
        &plan,
        input,
        state.clock.now(),
        state.payments.as_ref(),
        state.founding.as_ref(),
        state.binding.as_ref(),
    )
    .await;
    match result {
        Ok(c) => Json(CheckoutResponse::from(c)).into_response(),
        Err(e) => order_error(e),
    }
}

async fn post_change_plan(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body: ChangePlanBody = match json_body(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let plan = match caller_plan(&state, &headers).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let band = match band_of(&state, &plan.workspace_id).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let change = PlanChange {
        plan: body.plan,
        cycle: body.cycle,
        wabas: body.wabas,
        band,
    };
    let result = change_plan(
        &plan,
        change,
        state.clock.now(),
        state.payments.as_ref(),
        state.plans.as_ref(),
        state.publisher.as_ref(),
    )
    .await;
    match result {
        Ok(()) => match state.plans.get(&plan.workspace_id).await {
            Ok(Some(p)) => summary(&state, &p).await,
            Ok(None) => error(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
            Err(e) => internal_error(e),
        },
        Err(ChangeError::NoSubscription) => error(StatusCode::CONFLICT, "no_subscription"),
        Err(ChangeError::AlreadyOnPlan) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "already_on_plan")
        }
        Err(ChangeError::Order(e)) => order_error(e),
        Err(ChangeError::Payment(e)) => payment_error(e),
        Err(ChangeError::Storage(e)) => internal_error(e),
    }
}

async fn post_portal(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
) -> Response {
    let plan = match caller_plan(&state, &headers).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    match customer_portal(&plan, state.payments.as_ref()).await {
        Ok(url) => Json(PortalResponse { url }).into_response(),
        Err(PortalError::NoSubscription) => error(StatusCode::NOT_FOUND, "no_subscription"),
        Err(PortalError::Payment(e)) => payment_error(e),
    }
}

/// `Bytes` keeps the body raw: the signature covers the exact bytes.
async fn post_paddle_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(body) = std::str::from_utf8(&body) else {
        return error(StatusCode::BAD_REQUEST, "invalid_body");
    };
    let signature = headers
        .get(PADDLE_SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok());
    let event = match state.payments.verify_webhook(signature, body) {
        Ok(e) => e,
        Err(PaymentError::InvalidSignature) => {
            tracing::warn!("paddle webhook signature rejected");
            return error(StatusCode::UNAUTHORIZED, "invalid_signature");
        }
        Err(PaymentError::Malformed(m)) => {
            // Signed, so it is Paddle's: every retry would fail the same way
            // (e.g. a price id missing from PADDLE_PRICE_IDS). Stop the
            // retries, count it, alert; the operator fixes the config and
            // replays the event from Paddle's notification log.
            let head: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            tracing::error!(
                error = %m,
                event_id = head["event_id"].as_str().unwrap_or("?"),
                event_type = head["event_type"].as_str().unwrap_or("?"),
                "signed paddle webhook unreadable: fix config, replay from Paddle"
            );
            state.health.incr(counters::EVENT_ERROR, 1).await;
            return Json(WebhookAck {
                status: "unreadable",
            })
            .into_response();
        }
        Err(e) => return payment_error(e),
    };
    let ports = PaymentPorts {
        plans: state.plans.as_ref(),
        processed: state.processed.as_ref(),
        publisher: state.publisher.as_ref(),
        founding: state.founding.as_ref(),
        binding: state.binding.as_ref(),
    };
    match handle_payment_event(&event, state.clock.now(), ports).await {
        Ok(outcome) => Json(WebhookAck {
            status: outcome.as_str(),
        })
        .into_response(),
        // 5xx: Paddle retries; the event id was not marked.
        Err(e) => internal_error(e),
    }
}
