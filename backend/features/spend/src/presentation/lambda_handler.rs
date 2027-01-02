//! Estimated Spend user routes and Rate Card admin routes. Admin routes take
//! `AdminUser` (401 `unauthorized`, 403 `forbidden` / `mfa_required`, before
//! any input); user routes take `AuthUser`. Product-only (ADR-0008): they
//! live in `spend`, not in the generic `admin` Lambda.
//!
//! | route                                   | does                                         |
//! |-----------------------------------------|----------------------------------------------|
//! | `GET /spend/today`                      | Workspace-local today totals per currency    |
//! | `GET /spend/days?from&to`               | day totals in a date range (local dates)     |
//! | `GET /spend/breakdown?date&dimension`   | one day broken down by waba/phone/market/category |
//! | `GET /spend/reconcile?from&to`          | daily estimated vs Meta-Reported Spend      |
//! | `GET /spend/admin/rate-cards`           | version history, newest date first + status  |
//! | `POST /spend/admin/rate-cards`          | `{effective_from, csv, reason?}`: new version (201), audited |
//! | `GET /spend/admin/rate-cards/{id}`      | one version with every Market and rate       |
//! | `POST /spend/bsp-reconciliation`        | submit a BSP invoice (Workspace owner only), compare it |
//! | `GET /spend/bsp-reconciliation`         | latest saved submission and its comparison   |
//! | `GET /spend/bsp-reconciliation/{id}`    | one saved submission and its comparison      |
//!
//! Errors: 400 `invalid_body` | `invalid_query` | `invalid_effective_date` |
//! `reason_too_long` | `{"code":"invalid_rate_card","line":n,"problem":"<csv problem>"}` |
//! `{"code":"invalid_invoice","line":n,"problem":"<invoice problem>"}`,
//! 404 `not_found` | `workspace_not_found`, 409 `version_exists`.
//! BSP Reconciliation routes (ticket 39) need the `bsp_reconciliation` flag
//! and answer 403 `feature_disabled` when it is off for the Workspace.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::NaiveDate;
use infra_auth::{AdminUser, AuthUser, SharedVerifier};
use infra_clock::SharedClock;
use infra_event_bus::EventBus;
use infra_runtime::http::{error_response as error, json_body};

use shared_entities::flag_catalog::{BSP_RECONCILIATION, BUDGETS};

use crate::RateCardBookCache;
use crate::domain::entities::bsp_invoice::{
    InvoiceError, InvoiceRowInput, MAX_INVOICE_CSV_BYTES, normalize_currency, parse_invoice_csv,
    parse_period, validate_typed_rows,
};
use crate::domain::entities::rate_card::{MAX_CSV_BYTES, Operator, RateCardBook};
use crate::domain::frequency_cap::FrequencyCapStore;
use crate::domain::repositories::{
    BspInvoiceRepository, BudgetRepository, BudgetSignalPublisher, BudgetThresholds, Dimension,
    FxRateRepository, MAX_DAYS_RANGE, PricingStore, RateCardRepository, RepoError, SpendStore,
    WorkspaceInfo, WorkspaceSettingsInfo,
};
use crate::domain::usecases::bill_message::local_date;
use crate::domain::usecases::bsp_reconciliation::{
    CompareDeps, NewInvoice, compare_invoice, submit_invoice,
};
use crate::domain::usecases::budgets::{BudgetDeps, BudgetError, budgets_view, set_budget};
use crate::domain::usecases::fx::{FxRateCache, convert_amount};
use crate::domain::usecases::rate_cards::{
    UploadError, UploadRateCard, load_book, rate_card_detail, rate_card_history, upload_rate_card,
};
use crate::domain::usecases::reconcile::reconcile_days;
use crate::presentation::schemas::{
    BreakdownJson, BreakdownQuery, BreakdownRowJson, BspComparisonJson, BspInvoiceBody,
    BudgetsJson, CsvErrorJson, DayJson, DaysJson, DaysQuery, InvoiceErrorJson, ReconcileDayJson,
    ReconcileJson, SetBudgetBody, TodayJson, TotalsJson, UploadBody, VersionDetail, VersionJson,
    VersionList,
};

/// How long the SNS handler reuses a loaded Rate Card book.
const BOOK_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct AppState {
    pub rate_cards: Arc<dyn RateCardRepository>,
    pub spend: Arc<dyn SpendStore>,
    pub bsp: Arc<dyn BspInvoiceRepository>,
    pub fx: Arc<dyn FxRateRepository>,
    pub pricing: Arc<dyn PricingStore>,
    pub workspaces: Arc<dyn WorkspaceInfo>,
    pub budgets: Arc<dyn BudgetRepository>,
    pub budget_thresholds: Arc<dyn BudgetThresholds>,
    pub budget_signals: Arc<dyn BudgetSignalPublisher>,
    pub flags: Arc<infra_flags::Flags>,
    pub frequency_cap: Arc<dyn FrequencyCapStore>,
    pub bus: Arc<dyn EventBus>,
    pub clock: SharedClock,
    pub verifier: SharedVerifier,
    pub book_cache: RateCardBookCache,
}

impl AppState {
    /// Stored Rate Card versions, cached briefly (they change only on an
    /// operator upload).
    pub async fn rate_card_book(&self) -> Result<RateCardBook, RepoError> {
        loop {
            if let Some(book) = self.book_cache.get(BOOK_CACHE_TTL) {
                return Ok(book);
            }
            let generation = self.book_cache.generation();
            let book = load_book(self.rate_cards.as_ref()).await?;
            if self.book_cache.store(book.clone(), generation) {
                return Ok(book);
            }
            // An upload or seed invalidated the cache while loading; retry
            // instead of caching the pre-upload book.
        }
    }

    pub fn invalidate_rate_card_book(&self) {
        self.book_cache.invalidate();
    }

    pub fn budget_deps(&self) -> BudgetDeps<'_> {
        BudgetDeps {
            budgets: self.budgets.as_ref(),
            spend: self.spend.as_ref(),
            fx: self.fx.as_ref(),
            thresholds: self.budget_thresholds.as_ref(),
            workspaces: self.workspaces.as_ref(),
            signals: self.budget_signals.as_ref(),
        }
    }
}

impl FromRef<AppState> for SharedVerifier {
    fn from_ref(state: &AppState) -> Self {
        state.verifier.clone()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/spend/today", get(today))
        .route("/spend/days", get(days))
        .route("/spend/breakdown", get(breakdown))
        .route("/spend/reconcile", get(reconcile))
        .route("/spend/budgets", get(get_budgets).put(put_budget))
        .route(
            "/spend/bsp-reconciliation",
            get(latest_bsp).post(create_bsp),
        )
        .route("/spend/bsp-reconciliation/{id}", get(get_bsp))
        .route("/spend/admin/rate-cards", get(list).post(upload))
        .route("/spend/admin/rate-cards/{id}", get(detail))
        // The CSV travels inside a JSON string. JSON escaping can expand one
        // input byte to six (`\u00XX` for control characters), plus envelope
        // overhead for typed rows. Keep the layer above both parsers' byte
        // caps so the parsers answer `invalid_invoice` / `too_large` (or
        // `invalid_body` for malformed JSON) instead of Axum rejecting a
        // near-cap invoice before validation.
        .layer(DefaultBodyLimit::max(
            6 * MAX_CSV_BYTES.max(MAX_INVOICE_CSV_BYTES) + 4096,
        ))
        .with_state(state)
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!(error = %e, "spend storage failed");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

async fn caller_workspace(
    state: &AppState,
    user_id: &str,
) -> Result<(String, WorkspaceSettingsInfo), Response> {
    let workspace_id = match state.workspaces.workspace_of(user_id).await {
        Ok(Some(ws)) => ws,
        Ok(None) => return Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => return Err(internal(e)),
    };
    let settings = match state.workspaces.settings_of(&workspace_id).await {
        Ok(Some(s)) => s,
        Ok(None) => WorkspaceSettingsInfo {
            timezone: "UTC".to_owned(),
            currency: "USD".to_owned(),
        },
        Err(e) => return Err(internal(e)),
    };
    Ok((workspace_id, settings))
}

fn valid_date(s: &str) -> bool {
    s.len() == 10
        && NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .map(|d| d.format("%Y-%m-%d").to_string() == s)
            .unwrap_or(false)
}

async fn today(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let (ws, settings) = match caller_workspace(&state, user.id.as_str()).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let date = local_date(state.clock.now(), &settings.timezone)
        .or_else(|_| local_date(state.clock.now(), "UTC"))
        .expect("UTC is a valid time zone");
    let rows = match state.spend.day_totals(&ws, &date, &date).await {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let mut totals = Vec::with_capacity(rows.len());
    let mut fx_cache: FxRateCache = HashMap::new();
    for row in rows {
        let converted = match convert_amount(
            state.fx.as_ref(),
            &mut fx_cache,
            &settings.currency,
            &row.date,
            &row.currency,
            row.micros,
        )
        .await
        {
            Ok(c) => c,
            Err(e) => return internal(e),
        };
        totals.push(TotalsJson::converted(row, converted));
    }
    if totals.is_empty() {
        totals.push(TotalsJson {
            currency: settings.currency,
            micros: 0,
            messages: 0,
            free_messages: 0,
            unpriced_messages: 0,
            converted: false,
            rate_date: None,
        });
    }
    Json(TodayJson { date, totals }).into_response()
}

async fn days(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: Result<Query<DaysQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let (Some(from), Some(to)) = (q.from, q.to) else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    if !valid_date(&from) || !valid_date(&to) || from > to {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    }
    let from_date = NaiveDate::parse_from_str(&from, "%Y-%m-%d").expect("validated date");
    let to_date = NaiveDate::parse_from_str(&to, "%Y-%m-%d").expect("validated date");
    if (to_date - from_date).num_days() + 1 > MAX_DAYS_RANGE {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    }
    let (ws, settings) = match caller_workspace(&state, user.id.as_str()).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let rows = match state.spend.day_totals(&ws, &from, &to).await {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let mut days = Vec::with_capacity(rows.len());
    let mut fx_cache: FxRateCache = HashMap::new();
    for row in rows {
        let converted = match convert_amount(
            state.fx.as_ref(),
            &mut fx_cache,
            &settings.currency,
            &row.date,
            &row.currency,
            row.micros,
        )
        .await
        {
            Ok(c) => c,
            Err(e) => return internal(e),
        };
        days.push(DayJson::converted(row, converted));
    }
    Json(DaysJson { days }).into_response()
}

async fn breakdown(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: Result<Query<BreakdownQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let (Some(date), Some(dimension)) = (q.date, q.dimension) else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let Some(dimension) = Dimension::parse(&dimension) else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    if !valid_date(&date) {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    }
    let (ws, settings) = match caller_workspace(&state, user.id.as_str()).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let rows = match state.spend.breakdown(&ws, &date, dimension).await {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let mut out = Vec::with_capacity(rows.len());
    let mut fx_cache: FxRateCache = HashMap::new();
    for row in rows {
        let converted = match convert_amount(
            state.fx.as_ref(),
            &mut fx_cache,
            &settings.currency,
            &date,
            &row.currency,
            row.micros,
        )
        .await
        {
            Ok(c) => c,
            Err(e) => return internal(e),
        };
        out.push(BreakdownRowJson::converted(row, converted));
    }
    Json(BreakdownJson {
        date,
        dimension: dimension.as_str(),
        rows: out,
    })
    .into_response()
}

async fn reconcile(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: Result<Query<DaysQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(q)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    let (Some(from), Some(to)) = (q.from, q.to) else {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    };
    if !valid_date(&from) || !valid_date(&to) || from > to {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    }
    let from_date = NaiveDate::parse_from_str(&from, "%Y-%m-%d").expect("validated date");
    let to_date = NaiveDate::parse_from_str(&to, "%Y-%m-%d").expect("validated date");
    if (to_date - from_date).num_days() + 1 > MAX_DAYS_RANGE {
        return error(StatusCode::BAD_REQUEST, "invalid_query");
    }
    let (ws, _) = match caller_workspace(&state, user.id.as_str()).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let estimated = match state.spend.day_totals(&ws, &from, &to).await {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let meta = match state.pricing.meta_days(&ws, &from, &to).await {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let days = reconcile_days(&estimated, &meta)
        .into_iter()
        .map(ReconcileDayJson::from)
        .collect();
    Json(ReconcileJson { days }).into_response()
}

async fn get_budgets(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let (ws, can_edit) = match state.workspaces.membership(user.id.as_str()).await {
        Ok(Some(m)) => m,
        Ok(None) => return error(StatusCode::NOT_FOUND, "workspace_not_found"),
        Err(e) => return internal(e),
    };
    if !state.flags.enabled(BUDGETS, Some(&ws)).await {
        return error(StatusCode::FORBIDDEN, "feature_disabled");
    }
    match budgets_view(state.budgets.as_ref(), state.workspaces.as_ref(), &ws).await {
        Ok(view) => Json(BudgetsJson::new(view, can_edit)).into_response(),
        Err(e) => internal(e),
    }
}

async fn put_budget(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    body: Result<Json<SetBudgetBody>, JsonRejection>,
) -> Response {
    let (ws, owner) = match state.workspaces.membership(user.id.as_str()).await {
        Ok(Some(m)) => m,
        Ok(None) => return error(StatusCode::NOT_FOUND, "workspace_not_found"),
        Err(e) => return internal(e),
    };
    if !state.flags.enabled(BUDGETS, Some(&ws)).await {
        return error(StatusCode::FORBIDDEN, "feature_disabled");
    }
    if !owner {
        return error(StatusCode::FORBIDDEN, "forbidden");
    }
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(scope) = body.scope() else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_budget_scope");
    };
    let now = state.clock.now();
    match set_budget(
        state.budgets.as_ref(),
        &ws,
        scope,
        body.waba_id.as_deref(),
        body.amount_micros,
        user.id.as_str(),
        now,
    )
    .await
    {
        Ok(_) => match budgets_view(state.budgets.as_ref(), state.workspaces.as_ref(), &ws).await {
            Ok(view) => Json(BudgetsJson::new(view, true)).into_response(),
            Err(e) => internal(e),
        },
        Err(BudgetError::InvalidAmount) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_budget_amount")
        }
        Err(BudgetError::InvalidWaba) => error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_waba"),
        Err(BudgetError::InvalidScope) => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_budget_scope")
        }
        Err(BudgetError::Store(e)) => internal(e),
    }
}

fn repo_error(e: RepoError) -> Response {
    match e {
        RepoError::Exists => error(StatusCode::CONFLICT, "version_exists"),
        RepoError::Storage(e) => {
            tracing::error!(error = %e, "rate card storage failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
        RepoError::Unavailable(e) => {
            tracing::error!(error = %e, "dependency unavailable");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

async fn list(AdminUser(_): AdminUser, State(state): State<AppState>) -> Response {
    match rate_card_history(state.rate_cards.as_ref(), state.clock.now()).await {
        Ok(history) => Json(VersionList {
            items: history
                .iter()
                .map(|(c, s)| VersionJson::new(c, *s))
                .collect(),
        })
        .into_response(),
        Err(e) => repo_error(e),
    }
}

async fn detail(
    AdminUser(_): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match rate_card_detail(state.rate_cards.as_ref(), &id, state.clock.now()).await {
        Ok(Some((c, s))) => Json(VersionDetail::new(&c, s)).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => repo_error(e),
    }
}

async fn upload(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    body: Result<Json<UploadBody>, JsonRejection>,
) -> Response {
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let input = UploadRateCard {
        effective_from: &body.effective_from,
        csv: &body.csv,
        reason: body.reason,
        operator: Operator {
            id: user.id.as_str().to_owned(),
            email: user.email.clone(),
        },
    };
    match upload_rate_card(state.rate_cards.as_ref(), input, state.clock.now()).await {
        Ok((card, status)) => {
            state.invalidate_rate_card_book();
            (StatusCode::CREATED, Json(VersionJson::new(&card, status))).into_response()
        }
        Err(UploadError::EffectiveDate) => error(StatusCode::BAD_REQUEST, "invalid_effective_date"),
        Err(UploadError::ReasonTooLong) => error(StatusCode::BAD_REQUEST, "reason_too_long"),
        Err(UploadError::Csv(e)) => (
            StatusCode::BAD_REQUEST,
            Json(CsvErrorJson {
                code: "invalid_rate_card",
                line: e.line,
                problem: e.problem.as_str(),
            }),
        )
            .into_response(),
        Err(UploadError::Repo(e)) => repo_error(e),
    }
}

// ---------------------------------------------------------------------------
// BSP Reconciliation (ticket 39).
// ---------------------------------------------------------------------------

fn invoice_error(e: InvoiceError) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(InvoiceErrorJson {
            code: "invalid_invoice",
            line: e.line,
            problem: e.problem.as_str(),
        }),
    )
        .into_response()
}

async fn bsp_comparison_json(
    state: &AppState,
    invoice: crate::domain::entities::bsp_invoice::BspInvoice,
) -> Result<BspComparisonJson, Response> {
    let book = state.rate_card_book().await.map_err(internal)?;
    let deps = CompareDeps {
        pricing: state.pricing.as_ref(),
        fx: state.fx.as_ref(),
    };
    let rows = compare_invoice(&deps, &book, &invoice)
        .await
        .map_err(internal)?;
    Ok(BspComparisonJson::new(invoice, rows))
}

async fn bsp_workspace(state: &AppState, user_id: &str) -> Result<String, Response> {
    let (ws, _) = caller_workspace(state, user_id).await?;
    if !state.flags.enabled(BSP_RECONCILIATION, Some(&ws)).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    Ok(ws)
}

async fn latest_bsp(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    let ws = match bsp_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let invoice = match state.bsp.latest(&ws).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => return internal(e),
    };
    match bsp_comparison_json(&state, invoice).await {
        Ok(body) => Json(body).into_response(),
        Err(r) => r,
    }
}

async fn get_bsp(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    Path(id): Path<String>,
) -> Response {
    let ws = match bsp_workspace(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let invoice = match state.bsp.get(&ws, &id).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => return internal(e),
    };
    match bsp_comparison_json(&state, invoice).await {
        Ok(body) => Json(body).into_response(),
        Err(r) => r,
    }
}

async fn bsp_workspace_owner(state: &AppState, user_id: &str) -> Result<String, Response> {
    let (ws, owner) = match state.workspaces.membership(user_id).await {
        Ok(Some(m)) => m,
        Ok(None) => return Err(error(StatusCode::NOT_FOUND, "workspace_not_found")),
        Err(e) => return Err(internal(e)),
    };
    if !state.flags.enabled(BSP_RECONCILIATION, Some(&ws)).await {
        return Err(error(StatusCode::FORBIDDEN, "feature_disabled"));
    }
    if !owner {
        return Err(error(StatusCode::FORBIDDEN, "forbidden"));
    }
    Ok(ws)
}

async fn create_bsp(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    body: Result<Json<BspInvoiceBody>, JsonRejection>,
) -> Response {
    let ws = match bsp_workspace_owner(&state, user.id.as_str()).await {
        Ok(ws) => ws,
        Err(r) => return r,
    };
    let body = match json_body(body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let (csv, typed_rows) = match (body.csv, body.rows) {
        (Some(csv), None) => (Some(csv), None),
        (None, Some(rows)) => (None, Some(rows)),
        _ => return error(StatusCode::BAD_REQUEST, "invalid_body"),
    };
    let period = match parse_period(&body.period) {
        Some(p) => p,
        None => {
            return invoice_error(InvoiceError {
                line: 0,
                problem: crate::domain::entities::bsp_invoice::InvoiceProblem::Period,
            });
        }
    };
    let currency = match normalize_currency(&body.currency) {
        Some(c) => c,
        None => {
            return invoice_error(InvoiceError {
                line: 0,
                problem: crate::domain::entities::bsp_invoice::InvoiceProblem::Currency,
            });
        }
    };
    let rows = match (csv, typed_rows) {
        (Some(csv), None) => match parse_invoice_csv(&csv) {
            Ok(rows) => rows,
            Err(e) => return invoice_error(e),
        },
        (None, Some(raw)) => {
            let input: Vec<InvoiceRowInput> = raw.into_iter().map(Into::into).collect();
            match validate_typed_rows(&input) {
                Ok(rows) => rows,
                Err(e) => return invoice_error(e),
            }
        }
        _ => unreachable!("exclusivity checked above"),
    };
    let invoice = match submit_invoice(
        state.bsp.as_ref(),
        NewInvoice {
            workspace_id: ws,
            period: period.value,
            currency,
            rows,
            created_by: user.id.as_str().to_owned(),
        },
        state.clock.now(),
    )
    .await
    {
        Ok(invoice) => invoice,
        Err(e) => return internal(e),
    };
    match bsp_comparison_json(&state, invoice).await {
        Ok(body) => (StatusCode::CREATED, Json(body)).into_response(),
        Err(r) => r,
    }
}
