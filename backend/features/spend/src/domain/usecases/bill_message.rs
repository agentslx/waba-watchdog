//! Pure billing state machine and Workspace local date (ticket 29).
//!
//! - Bill once on the first billable `delivered` or `read`.
//! - `sent -> failed` never bills.
//! - Billability comes from `pricing.type` / `subtype`, never `billable`.
//!   Only a free entry point value is non-billable-free; everything else goes
//!   to `price_message` (the Service free tier is decided there).

use chrono_tz::Tz;
use shared_entities::observation::MessageStatusKind;

use crate::domain::entities::message_billing::{MessageBilling, PricingInfo, StatusEvent};

/// Pricing `type` / `subtype` values that mean "not billable" (free entry
/// point windows). Extend here when Meta adds another free value.
pub const FREE_VALUE_TYPES: &[&str] = &["free_entry_point"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Billability {
    Billable,
    NotBillable,
}

/// Case, `-` and `_` tolerant normalization of Meta's pricing values.
pub fn normalize_pricing_value(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace('-', "_")
}

/// Whether the pricing makes the message billable. Missing or unknown values
/// are billable: an unknown Category then becomes an honest `Unpriced`.
pub fn billability(pricing: Option<&PricingInfo>) -> Billability {
    let Some(pricing) = pricing else {
        return Billability::Billable;
    };
    let is_free = [pricing.pricing_type.as_deref(), pricing.subtype.as_deref()]
        .into_iter()
        .flatten()
        .any(|value| FREE_VALUE_TYPES.contains(&normalize_pricing_value(value).as_str()));
    if is_free {
        Billability::NotBillable
    } else {
        Billability::Billable
    }
}

/// What the caller should do with one status event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing changed (duplicate, or the message already has a final outcome).
    Nothing,
    /// Store the updated state without billing (e.g. `sent`, `failed`).
    Remember(MessageBilling),
    /// Bill (or record `NotBillable`) this message.
    Bill {
        billing: MessageBilling,
        billability: Billability,
    },
}

/// Decides the next step from the stored state and one status event.
pub fn decide(state: Option<&MessageBilling>, event: &StatusEvent) -> Action {
    let Some(existing) = state else {
        let billing = MessageBilling {
            wamid: event.wamid.clone(),
            waba_id: event.waba_id.clone(),
            phone_number_id: event.phone_number_id.clone(),
            recipient_country: event.recipient_country.clone(),
            pricing: event.pricing.clone(),
            first_seen_at: event.timestamp,
            outcome: None,
        };
        return if is_billable_status(event.status) {
            bill(billing)
        } else {
            Action::Remember(billing)
        };
    };
    if existing.outcome.is_some() {
        return Action::Nothing;
    }
    let mut next = existing.clone();
    next.first_seen_at = next.first_seen_at.min(event.timestamp);
    if next.waba_id.is_empty() {
        next.waba_id = event.waba_id.clone();
    }
    if next.phone_number_id.is_none() {
        next.phone_number_id = event.phone_number_id.clone();
    }
    if next.recipient_country.is_none() {
        next.recipient_country = event.recipient_country.clone();
    }
    next.pricing = PricingInfo::merge(next.pricing.as_ref(), event.pricing.as_ref());

    if is_billable_status(event.status) {
        bill(next)
    } else if &next == existing {
        Action::Nothing
    } else {
        Action::Remember(next)
    }
}

fn is_billable_status(status: MessageStatusKind) -> bool {
    matches!(
        status,
        MessageStatusKind::Delivered | MessageStatusKind::Read
    )
}

fn bill(billing: MessageBilling) -> Action {
    let billability = billability(billing.pricing.as_ref());
    Action::Bill {
        billing,
        billability,
    }
}

/// A Workspace time zone could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid time zone")]
pub struct InvalidTimezone;

/// The Workspace local date (`YYYY-MM-DD`) of a Unix timestamp.
pub fn local_date(at: i64, timezone: &str) -> Result<String, InvalidTimezone> {
    let tz: Tz = timezone.parse().map_err(|_| InvalidTimezone)?;
    let dt = chrono::DateTime::from_timestamp(at, 0).ok_or(InvalidTimezone)?;
    Ok(dt.with_timezone(&tz).format("%Y-%m-%d").to_string())
}
