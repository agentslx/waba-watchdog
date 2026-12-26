//! Admin routes for Discount Codes and the founding-member offer. Guarded by
//! `AdminUser` (401 `unauthorized`, 403 `forbidden`, checked before input).
//! Paddle is the source of truth; the list shows `billing`'s local copy, one
//! code is read fresh from Paddle. Codes are never listed publicly.
//!
//! | route                                           | does                                   |
//! |-------------------------------------------------|----------------------------------------|
//! | `GET /billing/admin/discounts`                  | `?limit=1..100&cursor=`: newest first  |
//! | `POST /billing/admin/discounts`                 | create (201)                           |
//! | `GET /billing/admin/discounts/{id}`             | one code, refreshed from Paddle        |
//! | `PUT /billing/admin/discounts/{id}`             | replace its terms                      |
//! | `POST /billing/admin/discounts/{id}/expire`     | `{reason?}`: unusable now (idempotent) |
//! | `GET /billing/admin/founding`                   | founding offer and seat counter        |
//! | `POST /billing/admin/founding`                  | `{reason?}`: set up the Paddle discount once |
//!
//! Body of create/edit: `{code, description?, kind: "percentage"|"flat",
//! percent? (1..100), amount_cents? (USD), plans: [{plan, cycle}] (empty =
//! all), expires_at?, usage_limit?, recur, recurring_intervals?,
//! regions_note?, reason?}`. Errors: 400 `invalid_discount` | `invalid_code`
//! | `invalid_amount` | `invalid_expiry` | `invalid_plans` |
//! `invalid_usage_limit` | `reason_too_long` | `invalid_query`, 409
//! `code_exists`, 404 `not_found`, 503 `payments_unavailable`. Writes are
//! audited (`billing.discount.created|updated|expired`,
//! `billing.founding.set_up`).

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use infra_auth::AdminUser;
use serde::{Deserialize, Serialize};
use shared_entities::entitlements::PlanId;

use crate::domain::entities::discount::{
    DiscountInput, DiscountRecord, DiscountValue, InputError, PlanCycle,
};
use crate::domain::entities::founding::{FOUNDING_LIMIT, FOUNDING_PERCENT_OFF, FoundingOffer};
use crate::domain::entities::overrides::Admin;
use crate::domain::entities::subscription::Cycle;
use crate::domain::usecases::discounts::{
    AdminAction, DiscountError, create_discount, discount_detail, expire_discount, list_discounts,
    update_discount,
};
use crate::domain::usecases::founding::set_up_founding;
use crate::presentation::lambda_handler::{AppState, payment_error};
use crate::presentation::schemas::{AdminRef, ErrorBody};

const DEFAULT_LIMIT: usize = 25;
const MAX_LIMIT: usize = 100;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/billing/admin/discounts", get(list).post(create))
        .route("/billing/admin/discounts/{id}", get(detail).put(edit))
        .route("/billing/admin/discounts/{id}/expire", post(expire))
        .route(
            "/billing/admin/founding",
            get(founding).post(founding_set_up),
        )
        .with_state(state)
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanCycleBody {
    pub plan: String,
    pub cycle: Cycle,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscountInputBody {
    pub code: String,
    #[serde(default)]
    pub description: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub percent: Option<u32>,
    #[serde(default)]
    pub amount_cents: Option<u64>,
    #[serde(default)]
    pub plans: Vec<PlanCycleBody>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub usage_limit: Option<u32>,
    #[serde(default)]
    pub recur: bool,
    #[serde(default)]
    pub recurring_intervals: Option<u32>,
    #[serde(default)]
    pub regions_note: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ReasonBody {
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Serialize)]
pub struct PlanCycleOut {
    pub plan: PlanId,
    pub cycle: Cycle,
}

#[derive(Serialize)]
pub struct DiscountBody {
    pub id: String,
    pub code: Option<String>,
    pub description: String,
    /// `percentage` | `flat`.
    pub kind: &'static str,
    pub percent: Option<u32>,
    pub amount_cents: Option<u64>,
    pub currency: Option<String>,
    pub plans: Vec<PlanCycleOut>,
    pub expires_at: Option<i64>,
    pub usage_limit: Option<u32>,
    pub times_used: u32,
    pub recur: bool,
    pub recurring_intervals: Option<u32>,
    pub regions_note: Option<String>,
    /// `active` | `expired` | `used_up`.
    pub status: &'static str,
    pub created_at: i64,
    pub updated_at: i64,
    pub created_by: Option<AdminRef>,
}

fn discount_body(r: DiscountRecord, now: i64) -> DiscountBody {
    let status = r.discount.status(now).as_str();
    let d = r.discount;
    let t = d.terms;
    let (kind, percent, amount_cents, currency) = match t.value {
        DiscountValue::Percent(p) => ("percentage", Some(p), None, None),
        DiscountValue::Flat { cents, currency } => ("flat", None, Some(cents), Some(currency)),
    };
    DiscountBody {
        id: d.id,
        code: t.code,
        description: t.description,
        kind,
        percent,
        amount_cents,
        currency,
        plans: t
            .plans
            .into_iter()
            .map(|p| PlanCycleOut {
                plan: p.plan,
                cycle: p.cycle,
            })
            .collect(),
        expires_at: t.expires_at,
        usage_limit: t.usage_limit,
        times_used: d.times_used,
        recur: t.recur,
        recurring_intervals: t.recurring_intervals,
        regions_note: t.regions_note,
        status,
        created_at: d.created_at,
        updated_at: d.updated_at,
        created_by: r.created_by.map(|a| AdminRef {
            id: a.id,
            email: a.email,
        }),
    }
}

#[derive(Serialize)]
pub struct DiscountListBody {
    pub items: Vec<DiscountBody>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize)]
pub struct FoundingBody {
    pub set_up: bool,
    pub discount_id: Option<String>,
    pub percent_off: u32,
    pub limit: u32,
    /// May exceed `limit` (checkouts opened before the last seat went).
    pub claimed: u32,
    pub remaining: u32,
}

fn founding_body(offer: Option<FoundingOffer>) -> FoundingBody {
    match offer {
        Some(o) => FoundingBody {
            set_up: true,
            remaining: o.remaining(),
            discount_id: Some(o.discount_id),
            percent_off: FOUNDING_PERCENT_OFF,
            limit: o.limit,
            claimed: o.claimed,
        },
        None => FoundingBody {
            set_up: false,
            discount_id: None,
            percent_off: FOUNDING_PERCENT_OFF,
            limit: FOUNDING_LIMIT,
            claimed: 0,
            remaining: FOUNDING_LIMIT,
        },
    }
}

fn discount_error(e: DiscountError) -> Response {
    let bad = |code| error(StatusCode::BAD_REQUEST, code);
    match e {
        DiscountError::Input(InputError::Code) => bad("invalid_code"),
        DiscountError::Input(InputError::Amount) => bad("invalid_amount"),
        DiscountError::Input(InputError::Expiry) => bad("invalid_expiry"),
        DiscountError::Input(InputError::Plans) => bad("invalid_plans"),
        DiscountError::Input(InputError::UsageLimit) => bad("invalid_usage_limit"),
        DiscountError::Input(InputError::Shape) => bad("invalid_discount"),
        DiscountError::ReasonTooLong => bad("reason_too_long"),
        DiscountError::CodeExists => error(StatusCode::CONFLICT, "code_exists"),
        DiscountError::NotFound => error(StatusCode::NOT_FOUND, "not_found"),
        DiscountError::Payment(e) => payment_error(e),
        DiscountError::Storage(e) => {
            tracing::error!(error = %e, "billing discount storage failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

/// Parses a create/edit body; `Err` is the error response.
fn parse_input(body: &Bytes) -> Result<(DiscountInput, Option<String>), Response> {
    let b: DiscountInputBody = serde_json::from_slice(body)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_discount"))?;
    let value = match (b.kind.as_str(), b.percent, b.amount_cents) {
        ("percentage", Some(p), None) => DiscountValue::Percent(p),
        ("flat", None, Some(cents)) => DiscountValue::Flat {
            cents,
            currency: "USD".to_owned(),
        },
        ("percentage" | "flat", _, _) => {
            return Err(error(StatusCode::BAD_REQUEST, "invalid_amount"));
        }
        _ => return Err(error(StatusCode::BAD_REQUEST, "invalid_discount")),
    };
    let plans = b
        .plans
        .into_iter()
        .map(|p| {
            PlanId::parse(&p.plan).map(|plan| PlanCycle {
                plan,
                cycle: p.cycle,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "invalid_plans"))?;
    Ok((
        DiscountInput {
            code: b.code,
            description: b.description,
            value,
            plans,
            expires_at: b.expires_at,
            usage_limit: b.usage_limit,
            recur: b.recur,
            recurring_intervals: b.recurring_intervals,
            regions_note: b.regions_note,
        },
        b.reason,
    ))
}

fn reason_body(body: &Bytes) -> Result<Option<String>, Response> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice::<ReasonBody>(body)
        .map(|b| b.reason)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "invalid_discount"))
}

fn action(user: infra_auth::User, reason: Option<String>, now: i64) -> AdminAction {
    AdminAction {
        admin: Admin {
            id: user.id.as_str().to_owned(),
            email: user.email,
        },
        reason,
        now,
    }
}

async fn list(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Response {
    let bad = || error(StatusCode::BAD_REQUEST, "invalid_query");
    let Ok(Query(q)) = query else { return bad() };
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return bad();
    }
    let cursor = q.cursor.filter(|c| !c.is_empty());
    if cursor
        .as_deref()
        .is_some_and(|c| c.len() % 2 != 0 || !c.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return bad();
    }
    match list_discounts(limit, cursor.as_deref(), state.discounts.as_ref()).await {
        Ok(page) => {
            let now = state.clock.now();
            Json(DiscountListBody {
                items: page
                    .items
                    .into_iter()
                    .map(|r| discount_body(r, now))
                    .collect(),
                next_cursor: page.next_cursor,
            })
            .into_response()
        }
        Err(e) => discount_error(e.into()),
    }
}

async fn create(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    body: Bytes,
) -> Response {
    let (input, reason) = match parse_input(&body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let by = action(user, reason, now);
    match create_discount(
        input,
        &by,
        state.payments.as_ref(),
        state.discounts.as_ref(),
    )
    .await
    {
        Ok(r) => (StatusCode::CREATED, Json(discount_body(r, now))).into_response(),
        Err(e) => discount_error(e),
    }
}

async fn detail(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match discount_detail(&id, state.payments.as_ref(), state.discounts.as_ref()).await {
        Ok(r) => Json(discount_body(r, state.clock.now())).into_response(),
        Err(e) => discount_error(e),
    }
}

async fn edit(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let (input, reason) = match parse_input(&body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let by = action(user, reason, now);
    match update_discount(
        &id,
        input,
        &by,
        state.payments.as_ref(),
        state.discounts.as_ref(),
    )
    .await
    {
        Ok(r) => Json(discount_body(r, now)).into_response(),
        Err(e) => discount_error(e),
    }
}

async fn expire(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let reason = match reason_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let now = state.clock.now();
    let by = action(user, reason, now);
    match expire_discount(&id, &by, state.payments.as_ref(), state.discounts.as_ref()).await {
        Ok(r) => Json(discount_body(r, now)).into_response(),
        Err(e) => discount_error(e),
    }
}

async fn founding(AdminUser(_): AdminUser, State(state): State<AppState>) -> Response {
    match state.founding.offer().await {
        Ok(o) => Json(founding_body(o)).into_response(),
        Err(e) => discount_error(e.into()),
    }
}

async fn founding_set_up(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    body: Bytes,
) -> Response {
    let reason = match reason_body(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let by = action(user, reason, state.clock.now());
    match set_up_founding(&by, state.payments.as_ref(), state.founding.as_ref()).await {
        Ok(o) => Json(founding_body(Some(o))).into_response(),
        Err(e) => discount_error(e),
    }
}
