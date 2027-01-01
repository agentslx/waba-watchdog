//! Seam 2: the per-message billing state machine (`decide`, `billability`)
//! and the Workspace local date helper. Pure; no storage.

use shared_entities::observation::{MessageStatus, MessageStatusKind, Pricing};
use spend::domain::entities::message_billing::{MessageBilling, Outcome, PricingInfo, StatusEvent};
use spend::domain::entities::rate_card::{
    EffectiveDate, RateCard, RateCardBook, RateCardSource, parse_rate_card_csv,
};
use spend::domain::usecases::bill_message::{Action, Billability, billability, decide, local_date};
use spend::domain::usecases::price_message::{MessageToPrice, Price, Unpriced, price_message};

const T0: i64 = 1_798_329_600; // 2026-12-27T00:00:00Z
const HOUR: i64 = 3_600;

fn event(status: MessageStatusKind, ts: i64, pricing: Option<PricingInfo>) -> StatusEvent {
    StatusEvent {
        waba_id: "1001".into(),
        phone_number_id: Some("2001".into()),
        wamid: "wamid-1".into(),
        status,
        timestamp: ts,
        recipient_country: Some("BR".into()),
        pricing,
    }
}

fn pricing(
    category: Option<&str>,
    pricing_type: Option<&str>,
    subtype: Option<&str>,
) -> Option<PricingInfo> {
    Some(PricingInfo {
        category: category.map(Into::into),
        pricing_type: pricing_type.map(Into::into),
        subtype: subtype.map(Into::into),
    })
}

fn billed(mut state: MessageBilling, outcome: Outcome) -> MessageBilling {
    state.outcome = Some(outcome);
    state
}

fn bill_action(action: Action) -> (MessageBilling, Billability) {
    match action {
        Action::Bill {
            billing,
            billability,
        } => (billing, billability),
        other => panic!("expected Bill, got {other:?}"),
    }
}

fn book() -> RateCardBook {
    let csv = "market,countries,currency,marketing,utility,authentication,authentication_international\n\
Brazil,BR,USD,0.0625,0.0068,0.0068,\nOther,*,USD,0.0604,0.0077,0.0213,\n";
    let card = RateCard {
        id: "2026-10-01.repo".into(),
        effective_from: EffectiveDate::parse("2026-10-01").unwrap(),
        source: RateCardSource::Repo,
        uploaded_at: T0 - 24 * HOUR,
        uploaded_by: None,
        reason: None,
        markets: parse_rate_card_csv(csv).unwrap(),
    };
    RateCardBook::new(vec![card])
}

fn price_for(state: &MessageBilling) -> Price {
    let category = state.pricing.as_ref().and_then(|p| p.category.as_deref());
    price_message(
        &book(),
        &MessageToPrice {
            at: state.first_seen_at,
            recipient_country: state.recipient_country.as_deref(),
            category,
            service_sent_before: 0,
        },
    )
}

#[test]
fn bills_once_on_the_first_delivered_status() {
    let e = event(
        MessageStatusKind::Delivered,
        T0,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let (state, billable) = bill_action(decide(None, &e));
    assert_eq!(billable, Billability::Billable);
    assert_eq!(state.wamid, "wamid-1");
    assert_eq!(state.first_seen_at, T0);
    assert!(
        state.outcome.is_none(),
        "decide leaves the outcome to pricing"
    );

    let final_state = billed(
        state.clone(),
        Outcome::Unpriced {
            reason: "test".into(),
        },
    );
    assert_eq!(decide(Some(&final_state), &e), Action::Nothing);
    let read = event(
        MessageStatusKind::Read,
        T0 + HOUR,
        pricing(Some("marketing"), Some("regular"), None),
    );
    assert_eq!(decide(Some(&final_state), &read), Action::Nothing);
}

#[test]
fn a_failed_or_sent_status_never_bills() {
    let sent = event(
        MessageStatusKind::Sent,
        T0,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let action = decide(None, &sent);
    let remembered = match action {
        Action::Remember(s) => s,
        other => panic!("expected Remember, got {other:?}"),
    };
    assert!(remembered.outcome.is_none());

    let failed = event(
        MessageStatusKind::Failed,
        T0 + HOUR,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let action = decide(Some(&remembered), &failed);
    assert!(matches!(action, Action::Remember(_) | Action::Nothing));
}

#[test]
fn duplicates_do_not_bill_twice() {
    let e = event(
        MessageStatusKind::Delivered,
        T0,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let (state, _) = bill_action(decide(None, &e));
    let final_state = billed(
        state,
        Outcome::Unpriced {
            reason: "test".into(),
        },
    );
    assert_eq!(decide(Some(&final_state), &e), Action::Nothing);
}

#[test]
fn read_without_delivered_bills_and_out_of_order_statuses_are_ignored_once_billed() {
    let read = event(
        MessageStatusKind::Read,
        T0 + 2 * HOUR,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let (state, _) = bill_action(decide(None, &read));

    let final_state = billed(
        state,
        Outcome::Unpriced {
            reason: "test".into(),
        },
    );
    let delivered = event(
        MessageStatusKind::Delivered,
        T0 + HOUR,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let sent = event(
        MessageStatusKind::Sent,
        T0,
        pricing(Some("marketing"), Some("regular"), None),
    );
    assert_eq!(decide(Some(&final_state), &delivered), Action::Nothing);
    assert_eq!(decide(Some(&final_state), &sent), Action::Nothing);
}

#[test]
fn first_seen_at_is_the_earliest_status_timestamp_and_pricing_is_remembered_from_sent() {
    let sent = event(
        MessageStatusKind::Sent,
        T0,
        pricing(Some("marketing"), Some("regular"), None),
    );
    let remembered = match decide(None, &sent) {
        Action::Remember(s) => s,
        other => panic!("expected Remember, got {other:?}"),
    };
    assert_eq!(
        remembered.pricing.as_ref().unwrap().category.as_deref(),
        Some("marketing")
    );

    // Delivered arrives later and without pricing: use sent's pricing and the
    // earliest timestamp (T0) for the Rate Card version.
    let delivered = event(MessageStatusKind::Delivered, T0 + HOUR, None);
    let (state, billable) = bill_action(decide(Some(&remembered), &delivered));
    assert_eq!(billable, Billability::Billable);
    assert_eq!(state.first_seen_at, T0);
    assert_eq!(
        state.pricing.as_ref().unwrap().category.as_deref(),
        Some("marketing")
    );
}

#[test]
fn pricing_from_a_later_status_is_remembered_when_missing_on_the_first() {
    let sent = event(MessageStatusKind::Sent, T0, None);
    let remembered = match decide(None, &sent) {
        Action::Remember(s) => s,
        other => panic!("expected Remember, got {other:?}"),
    };
    let delivered = event(
        MessageStatusKind::Delivered,
        T0 + HOUR,
        pricing(Some("utility"), Some("regular"), None),
    );
    let (state, _) = bill_action(decide(Some(&remembered), &delivered));
    assert_eq!(
        state.pricing.as_ref().unwrap().category.as_deref(),
        Some("utility")
    );
}

#[test]
fn free_entry_point_in_type_or_subtype_is_not_billable_and_tolerates_spelling() {
    for (ty, subtype) in [
        (Some("free_entry_point"), None),
        (Some("FREE-ENTRY-POINT"), None),
        (Some("Free_Entry_Point"), None),
        (None, Some("free_entry_point")),
        (Some("regular"), Some("free-entry-point")),
    ] {
        let pricing = pricing(Some("marketing"), ty, subtype);
        assert_eq!(
            billability(pricing.as_ref()),
            Billability::NotBillable,
            "{ty:?}/{subtype:?}"
        );
        let e = event(MessageStatusKind::Delivered, T0, pricing);
        let (_, b) = bill_action(decide(None, &e));
        assert_eq!(b, Billability::NotBillable, "{ty:?}/{subtype:?}");
    }
}

#[test]
fn free_tier_and_free_customer_service_are_billable_and_land_on_free_via_the_engine() {
    // Service category: the engine's own 1,000/month free tier decides Free.
    let p = pricing(
        Some("service"),
        Some("free_customer_service"),
        Some("free_tier"),
    );
    assert_eq!(billability(p.as_ref()), Billability::Billable);
    let e = event(MessageStatusKind::Delivered, T0, p);
    let (state, _) = bill_action(decide(None, &e));
    match price_for(&state) {
        Price::Free { .. } => {}
        other => panic!("expected Free, got {other:?}"),
    }
    // Other categories with those values stay billable and are priced normally.
    let p = pricing(
        Some("utility"),
        Some("free_customer_service"),
        Some("free_tier"),
    );
    assert_eq!(billability(p.as_ref()), Billability::Billable);
    let e = event(MessageStatusKind::Delivered, T0, p);
    let (state, _) = bill_action(decide(None, &e));
    assert!(matches!(price_for(&state), Price::Priced(_)));
}

#[test]
fn missing_or_unknown_type_is_billable() {
    for pricing in [
        None,
        Some(PricingInfo {
            category: Some("marketing".into()),
            pricing_type: None,
            subtype: None,
        }),
        pricing(
            Some("marketing"),
            Some("something_new"),
            Some("something_new"),
        ),
    ] {
        assert_eq!(billability(pricing.as_ref()), Billability::Billable);
        let e = event(MessageStatusKind::Delivered, T0, pricing);
        let (_, b) = bill_action(decide(None, &e));
        assert_eq!(b, Billability::Billable);
    }
}

#[test]
fn the_deprecated_billable_flag_is_ignored() {
    let status = |pricing_type: &str, billable: bool| MessageStatus {
        waba_id: "1001".into(),
        phone_number_id: Some("2001".into()),
        wamid: "wamid-1".into(),
        status: MessageStatusKind::Delivered,
        timestamp: T0,
        recipient_country: Some("BR".into()),
        recipient_hash: None,
        pricing: Some(Pricing {
            pricing_model: None,
            category: Some("marketing".into()),
            pricing_type: Some(pricing_type.into()),
            subtype: None,
            billable: Some(billable),
        }),
        errors: vec![],
        template_id: None,
    };

    // billable=false does not stop a regular message from being billable.
    let e = StatusEvent::from_status(&status("regular", false));
    assert_eq!(billability(e.pricing.as_ref()), Billability::Billable);
    // billable=true does not make a free entry point billable.
    let e = StatusEvent::from_status(&status("free_entry_point", true));
    assert_eq!(billability(e.pricing.as_ref()), Billability::NotBillable);
}

#[test]
fn missing_pricing_on_a_billable_status_is_unpriced_unknown_category() {
    let e = event(MessageStatusKind::Delivered, T0, None);
    let (state, billable) = bill_action(decide(None, &e));
    assert_eq!(billable, Billability::Billable);
    match price_for(&state) {
        Price::Unpriced(Unpriced::UnknownCategory) => {}
        other => panic!("expected Unpriced(unknown_category), got {other:?}"),
    }
}

#[test]
fn local_date_uses_the_workspace_timezone_and_handles_midnight() {
    // 2026-12-27T00:00:00Z
    assert_eq!(local_date(T0, "UTC").unwrap(), "2026-12-27");
    // UTC+5:30: 2026-12-27T18:30:00Z is 2026-12-28 00:00 in Asia/Kolkata.
    let kolkata_midnight = T0 + 18 * HOUR + 30 * 60;
    assert_eq!(
        local_date(kolkata_midnight - 1, "Asia/Kolkata").unwrap(),
        "2026-12-27"
    );
    assert_eq!(
        local_date(kolkata_midnight, "Asia/Kolkata").unwrap(),
        "2026-12-28"
    );
    // UTC-10: 2026-12-27T10:00:00Z is 2026-12-27 00:00 in Pacific/Honolulu.
    let honolulu_midnight = T0 + 10 * HOUR;
    assert_eq!(
        local_date(honolulu_midnight - 1, "Pacific/Honolulu").unwrap(),
        "2026-12-26"
    );
    assert_eq!(
        local_date(honolulu_midnight, "Pacific/Honolulu").unwrap(),
        "2026-12-27"
    );
    assert!(local_date(T0, "Not/A_Zone").is_err());
}
