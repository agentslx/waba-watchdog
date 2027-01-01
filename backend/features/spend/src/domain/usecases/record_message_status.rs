//! Orchestration of one `observation.message_status` (ticket 29): load the
//! per-message state, let the pure state machine decide, then price and write
//! the state + counters in one transaction.

use shared_entities::observation::MessageStatus;

use crate::domain::entities::message_billing::{MessageBilling, Outcome, StatusEvent};
use crate::domain::entities::meta_spend::PRICING_ANALYTICS_KIND;
use crate::domain::entities::rate_card::{Category, RateCardBook};
use crate::domain::repositories::{
    DayAdd, Dimension, PricingStore, RepoError, ServiceAdd, SpendStore, WorkspaceInfo,
    WorkspaceSettingsInfo,
};
use crate::domain::usecases::bill_message::{Action, Billability, decide, local_date};
use crate::domain::usecases::budgets::{BudgetDeps, evaluate_after_spend};
use crate::domain::usecases::price_message::{
    MessageToPrice, Price, SERVICE_FREE_PER_MONTH, market_name, price_message, service_month,
};

const UNKNOWN: &str = "unknown";
const DEFAULT_TIMEZONE: &str = "UTC";
const DEFAULT_CURRENCY: &str = "USD";

/// Records one status Observation for a Workspace. Safe to call more than
/// once with the same status: a billed message stays billed once.
#[allow(clippy::too_many_arguments)] // the orchestration entry passes every port explicitly
pub async fn record_message_status(
    store: &dyn SpendStore,
    pricing: &dyn PricingStore,
    workspace_info: &dyn WorkspaceInfo,
    book: &RateCardBook,
    budgets: &BudgetDeps<'_>,
    workspace_id: &str,
    status: &MessageStatus,
    now: i64,
) -> Result<(), RepoError> {
    let event = StatusEvent::from_status(status);
    // Statuses before the WABA's pricing_analytics poll watermark were already
    // priced by the poller (status lag / retried webhook deliveries after a
    // Polling -> Webhook switch). Skip them so they do not bill twice.
    if let Some(covered_until) = pricing
        .covered_until(&status.waba_id, PRICING_ANALYTICS_KIND)
        .await?
        && event.timestamp < covered_until
    {
        tracing::debug!(
            waba_id = %status.waba_id,
            wamid = %status.wamid,
            timestamp = event.timestamp,
            covered_until,
            "status before the pricing_analytics poll watermark skipped"
        );
        return Ok(());
    }
    let state = store.message(workspace_id, &status.wamid).await?;
    match decide(state.as_ref(), &event) {
        Action::Nothing => Ok(()),
        Action::Remember(billing) => {
            // A lost race means another delivery stored the same state.
            let _ = store.remember(workspace_id, &billing).await?;
            Ok(())
        }
        Action::Bill {
            billing,
            billability,
        } => {
            let settings =
                workspace_info
                    .settings_of(workspace_id)
                    .await?
                    .unwrap_or(WorkspaceSettingsInfo {
                        timezone: DEFAULT_TIMEZONE.to_owned(),
                        currency: DEFAULT_CURRENCY.to_owned(),
                    });
            let (outcome, service) = match billability {
                Billability::NotBillable => (Outcome::NotBillable, None),
                Billability::Billable => bill_outcome(store, book, workspace_id, &billing).await?,
            };
            let not_billable_market = match &outcome {
                Outcome::NotBillable => market_name(
                    book,
                    billing.first_seen_at,
                    billing.recipient_country.as_deref(),
                ),
                _ => None,
            };

            let date = local_date(event.timestamp, &settings.timezone)
                .or_else(|_| local_date(event.timestamp, DEFAULT_TIMEZONE))
                .expect("UTC is a valid time zone");

            // Free, NotBillable and Unpriced rows have no rate-card currency,
            // so they use the Workspace currency. A mid-month Workspace
            // currency change splits those rows across two currencies.
            let currency;
            let market: Option<&str>;
            let category: Option<&str>;
            let micros;
            let free;
            let unpriced;
            match &outcome {
                Outcome::Priced {
                    micros: m,
                    currency: c,
                    market: mk,
                    category: cat,
                    ..
                } => {
                    currency = c.clone();
                    market = Some(mk.as_str());
                    category = Some(cat.as_str());
                    micros = *m;
                    free = 0;
                    unpriced = 0;
                }
                Outcome::Free { market: mk } => {
                    currency = settings.currency.clone();
                    market = mk.as_deref();
                    category = Some(Category::Service.as_str());
                    micros = 0;
                    free = 1;
                    unpriced = 0;
                }
                Outcome::NotBillable => {
                    currency = settings.currency.clone();
                    market = not_billable_market.as_deref();
                    category = known_category(&billing);
                    micros = 0;
                    free = 1;
                    unpriced = 0;
                }
                Outcome::Unpriced { .. } => {
                    currency = settings.currency.clone();
                    market = None;
                    category = known_category(&billing);
                    micros = 0;
                    free = 0;
                    unpriced = 1;
                }
            }

            let day_adds = build_day_adds(
                &date,
                &billing,
                &currency,
                market.unwrap_or(UNKNOWN),
                category.unwrap_or(UNKNOWN),
                micros,
                free,
                unpriced,
            );
            let final_state = billing.with_outcome(outcome);
            // A lost race means another delivery billed the message meanwhile.
            let applied = store
                .apply_billing(workspace_id, &final_state, service.as_ref(), &day_adds)
                .await?;
            if applied {
                // Best-effort after the billing transaction commits
                // (matching the poller path in `poll_pricing`): a failure
                // here must not fail the SNS delivery, because a redelivery
                // makes `apply_billing` a no-op and evaluation would never
                // be retried - the day's threshold check would be lost.
                // Accepted trade-off: the next spend write re-evaluates.
                if let Err(e) =
                    evaluate_after_spend(budgets, workspace_id, &final_state.waba_id, now).await
                {
                    tracing::warn!(
                        waba_id = %final_state.waba_id,
                        error = %e,
                        "Budget evaluation after webhook spend write failed"
                    );
                }
            }
            Ok(())
        }
    }
}

fn known_category(billing: &MessageBilling) -> Option<&'static str> {
    billing
        .pricing
        .as_ref()
        .and_then(|p| p.category.as_deref())
        .and_then(Category::from_meta)
        .map(Category::as_str)
}

async fn bill_outcome(
    store: &dyn SpendStore,
    book: &RateCardBook,
    workspace_id: &str,
    billing: &MessageBilling,
) -> Result<(Outcome, Option<ServiceAdd>), RepoError> {
    let raw_category = billing.pricing.as_ref().and_then(|p| p.category.as_deref());
    let is_service = raw_category
        .and_then(Category::from_meta)
        .is_some_and(|c| c == Category::Service);
    let month = service_month(billing.first_seen_at);

    let (service_before, service_add) = if is_service {
        match billing.phone_number_id.as_deref() {
            Some(phone) => {
                let before = store.service_count(workspace_id, phone, &month).await?;
                (
                    before,
                    Some(ServiceAdd {
                        phone_number_id: phone.to_owned(),
                        month,
                    }),
                )
            }
            // Missing phone_number_id: treat as past the free tier, never free.
            None => (SERVICE_FREE_PER_MONTH, None),
        }
    } else {
        (0, None)
    };

    let price = price_message(
        book,
        &MessageToPrice {
            at: billing.first_seen_at,
            recipient_country: billing.recipient_country.as_deref(),
            category: raw_category,
            service_sent_before: service_before,
        },
    );
    let outcome = match price {
        Price::Priced(p) => Outcome::Priced {
            micros: p.amount.micros,
            currency: p.amount.currency,
            market: p.market,
            category: p.category.as_str().to_owned(),
            rate_card_id: p.rate_card_id,
        },
        Price::Free { market, .. } => Outcome::Free { market },
        Price::Unpriced(reason) => Outcome::Unpriced {
            reason: reason.as_str().to_owned(),
        },
    };
    Ok((outcome, service_add))
}

#[allow(clippy::too_many_arguments)]
fn build_day_adds(
    date: &str,
    billing: &MessageBilling,
    currency: &str,
    market: &str,
    category: &str,
    micros: i64,
    free: i64,
    unpriced: i64,
) -> Vec<DayAdd> {
    let add = |dimension: Dimension, value: &str| DayAdd {
        date: date.to_owned(),
        dimension,
        value: value.to_owned(),
        currency: currency.to_owned(),
        micros,
        messages: 1,
        free_messages: free,
        unpriced_messages: unpriced,
    };
    let mut adds = vec![
        add(Dimension::Total, ""),
        add(Dimension::Waba, &billing.waba_id),
        add(Dimension::Market, market),
        add(Dimension::Category, category),
    ];
    if let Some(phone) = billing.phone_number_id.as_deref() {
        adds.push(add(Dimension::Phone, phone));
    }
    adds
}
