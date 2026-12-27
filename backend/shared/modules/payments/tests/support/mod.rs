//! Test support: Paddle-shaped JSON (as recorded from the Paddle Billing API
//! and webhooks) built from port types, and a wiremock-backed Paddle.
#![allow(dead_code)]

use std::sync::Arc;

use infra_clock::FakeClock;
use infra_payments::paddle::{AgencyTiers, Paddle, PaddleConfig, PriceBook, signature_header};
use infra_payments::{
    BillingCycle, Discount, DiscountAmount, DiscountStatus, PlanPrice, Subscription,
    SubscriptionStatus, WebhookEvent, WebhookEventType, WebhookRequest,
};
use serde_json::{Value, json};
use wiremock::MockServer;

/// Fake values only.
pub const API_KEY: &str = "pdl_sdbx_apikey_fake";
pub const WEBHOOK_SECRET: &str = "pdl_ntfset_fake_secret";
/// 2027-01-01T00:00:00Z
pub const T0: i64 = 1_798_761_600;

pub const PRICES: &str = "starter_monthly=pri_starter_m,starter_annual=pri_starter_y,\
pro_monthly=pri_pro_m,pro_annual=pri_pro_y,agency_monthly=pri_agency_m,agency_annual=pri_agency_y,\
agency_extra_waba_monthly=pri_extra_m,agency_extra_waba_annual=pri_extra_y,\
agency_bulk_waba_monthly=pri_bulk_m,agency_bulk_waba_annual=pri_bulk_y";

pub const TIERS: AgencyTiers = AgencyTiers {
    included: 10,
    bulk_from: 51,
};

pub fn paddle(api_base: &str, clock: &FakeClock) -> Paddle {
    Paddle::new(
        PaddleConfig {
            api_base: api_base.to_owned(),
            api_key: API_KEY.to_owned(),
            webhook_secret: WEBHOOK_SECRET.to_owned(),
            prices: PriceBook::parse(PRICES).unwrap(),
            agency: TIERS,
            tolerance_secs: 300,
            clock: Arc::new(clock.clone()),
        },
        infra_http::client(infra_http::DEFAULT_TIMEOUT),
    )
}

pub async fn paddle_with_server() -> (Paddle, MockServer, FakeClock) {
    let server = MockServer::start().await;
    let clock = FakeClock::at(T0);
    (paddle(&server.uri(), &clock), server, clock)
}

/// RFC 3339 UTC with microseconds, as Paddle writes timestamps.
pub fn rfc3339_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let micros = ms.rem_euclid(1000) * 1000;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{micros:06}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn price(id: &str, cycle: BillingCycle) -> Value {
    let interval = match cycle {
        BillingCycle::Monthly => "month",
        BillingCycle::Annual => "year",
    };
    json!({
        "id": id, "product_id": "pro_01fake", "type": "standard", "status": "active",
        "billing_cycle": {"interval": interval, "frequency": 1},
        "unit_price": {"amount": "0", "currency_code": "USD"}
    })
}

fn item(id: &str, cycle: BillingCycle, quantity: u32) -> Value {
    json!({"status": "active", "quantity": quantity, "recurring": true, "price": price(id, cycle)})
}

fn suffix(cycle: BillingCycle) -> &'static str {
    match cycle {
        BillingCycle::Monthly => "m",
        BillingCycle::Annual => "y",
    }
}

/// Paddle `subscription` entity for `s` (prices from [`PRICES`]).
pub fn subscription_json(s: &Subscription) -> Value {
    let c = suffix(s.cycle);
    let mut items = vec![item(&format!("pri_{}_{c}", s.plan), s.cycle, 1)];
    if s.plan == "agency" {
        let total = s.quantity;
        let extra = total
            .min(TIERS.bulk_from - 1)
            .saturating_sub(TIERS.included);
        let bulk = total.saturating_sub(TIERS.bulk_from - 1);
        if extra > 0 {
            items.push(item(&format!("pri_extra_{c}"), s.cycle, extra));
        }
        if bulk > 0 {
            items.push(item(&format!("pri_bulk_{c}"), s.cycle, bulk));
        }
    }
    let status = match s.status {
        SubscriptionStatus::Trialing => "trialing",
        SubscriptionStatus::Active => "active",
        SubscriptionStatus::PastDue => "past_due",
        SubscriptionStatus::Paused => "paused",
        SubscriptionStatus::Canceled => "canceled",
    };
    let interval = match s.cycle {
        BillingCycle::Monthly => "month",
        BillingCycle::Annual => "year",
    };
    json!({
        "id": s.id.as_str(),
        "status": status,
        "customer_id": s.customer_id.as_str(),
        "address_id": "add_01fake",
        "business_id": null,
        "currency_code": "USD",
        "created_at": rfc3339_ms(T0 * 1000),
        "updated_at": rfc3339_ms(T0 * 1000),
        "started_at": rfc3339_ms(T0 * 1000),
        "first_billed_at": rfc3339_ms(T0 * 1000),
        "next_billed_at": s.current_period_ends_at.map(|t| rfc3339_ms(t * 1000)),
        "paused_at": null,
        "canceled_at": null,
        "collection_mode": "automatic",
        "billing_details": null,
        "current_billing_period": s.current_period_ends_at.map(|t| json!({
            "starts_at": rfc3339_ms(T0 * 1000), "ends_at": rfc3339_ms(t * 1000)
        })),
        "billing_cycle": {"interval": interval, "frequency": 1},
        "scheduled_change": if s.cancel_at_period_end {
            json!({"action": "cancel", "effective_at": s.current_period_ends_at.map(|t| rfc3339_ms(t * 1000)), "resume_at": null})
        } else { Value::Null },
        "items": items,
        "custom_data": s.workspace_id.as_ref().map(|w| json!({"workspace_id": w, "workspace_token": s.workspace_token})),
        "management_urls": {"update_payment_method": null, "cancel": "https://sandbox-buyer-portal.paddle.com/fake"},
        "discount": s.discount_id.as_ref().map(|d| json!({
            "id": d.as_str(), "starts_at": rfc3339_ms(T0 * 1000), "ends_at": null
        })),
        "import_meta": null
    })
}

pub fn event_type_str(t: &WebhookEventType) -> String {
    match t {
        WebhookEventType::SubscriptionCreated => "subscription.created".to_owned(),
        WebhookEventType::SubscriptionUpdated => "subscription.updated".to_owned(),
        WebhookEventType::SubscriptionCanceled => "subscription.canceled".to_owned(),
        WebhookEventType::SubscriptionPastDue => "subscription.past_due".to_owned(),
        WebhookEventType::TransactionCompleted => "transaction.completed".to_owned(),
        WebhookEventType::TransactionPaymentFailed => "transaction.payment_failed".to_owned(),
        WebhookEventType::Other(t) => t.clone(),
    }
}

/// Paddle webhook body for `e` (transaction events carry a stub transaction).
pub fn webhook_body(e: &WebhookEvent) -> String {
    let data = match &e.subscription {
        Some(s) => subscription_json(s),
        None => json!({"id": "txn_01fake", "status": "completed", "subscription_id": "sub_1"}),
    };
    json!({
        "event_id": e.id,
        "event_type": event_type_str(&e.event_type),
        "occurred_at": rfc3339_ms(e.occurred_at_ms),
        "notification_id": "ntf_01fake",
        "data": data
    })
    .to_string()
}

/// A Paddle webhook for `e`, signed now.
pub fn signed(e: &WebhookEvent, clock: &FakeClock) -> WebhookRequest {
    use infra_clock::Clock;
    let body = webhook_body(e);
    WebhookRequest {
        signature: Some(signature_header(WEBHOOK_SECRET, clock.now(), &body)),
        body,
    }
}

/// Paddle price ids of `p` (as in [`PRICES`]): base, plus Agency per-WABA.
pub fn price_ids(p: &PlanPrice) -> Vec<String> {
    let c = suffix(p.cycle);
    let mut ids = vec![format!("pri_{}_{c}", p.plan)];
    if p.plan == "agency" {
        ids.push(format!("pri_extra_{c}"));
        ids.push(format!("pri_bulk_{c}"));
    }
    ids
}

/// Paddle `discount` entity for `d`.
pub fn discount_json(d: &Discount) -> Value {
    let (kind, amount, currency) = match &d.amount {
        DiscountAmount::Percent(p) => ("percentage", p.to_string(), Value::Null),
        DiscountAmount::Flat { cents, currency } => ("flat", cents.to_string(), json!(currency)),
    };
    let restrict: Vec<String> = d.restrict_to.iter().flat_map(price_ids).collect();
    json!({
        "id": d.id.as_str(),
        "status": match d.status { DiscountStatus::Active => "active", DiscountStatus::Archived => "archived" },
        "description": d.description,
        "enabled_for_checkout": true,
        "code": d.code,
        "type": kind,
        "mode": "standard",
        "amount": amount,
        "currency_code": currency,
        "recur": d.recur,
        "maximum_recurring_intervals": d.recurring_intervals,
        "usage_limit": d.usage_limit,
        "restrict_to": if restrict.is_empty() { Value::Null } else { json!(restrict) },
        "expires_at": d.expires_at.map(|t| rfc3339_ms(t * 1000)),
        "custom_data": d.note.as_ref().map(|n| json!({"note": n})),
        "times_used": d.times_used,
        "discount_group_id": null,
        "created_at": rfc3339_ms(d.created_at * 1000),
        "updated_at": rfc3339_ms(d.updated_at * 1000),
        "import_meta": null
    })
}

/// Paddle error body.
pub fn paddle_error(code: &str) -> Value {
    json!({
        "error": {"type": "request_error", "code": code, "detail": "fake",
                  "documentation_url": format!("https://developer.paddle.com/errors/discounts/{code}")},
        "meta": {"request_id": "r-err"}
    })
}
