//! Seam 1: `observation.message_status` events become per-message billing
//! state and Estimated Spend counters. Asserts stored state through the pub
//! row types (tables API) and the user API.

mod common;

use common::{CUSTOMER, CUSTOMER2, T0, TestApp, app, json};
use infra_event_bus::Envelope;
use shared_entities::observation::{self, MessageStatus, MessageStatusKind, Pricing};
use spend::data::spend_store::{
    DbSpendStore, MessageBillingRow, OutcomeRow, ServiceMonthRow, SpendDayRow,
};
use spend::domain::repositories::SpendStore;

const HOUR: i64 = 3_600;
const JAN_1_2027: i64 = 1_798_761_600;

#[allow(clippy::too_many_arguments)] // test builder: every field of the status under test
fn status(
    wamid: &str,
    kind: MessageStatusKind,
    timestamp: i64,
    country: Option<&str>,
    category: Option<&str>,
    pricing_type: Option<&str>,
    subtype: Option<&str>,
    phone: Option<&str>,
) -> MessageStatus {
    MessageStatus {
        waba_id: "1001".into(),
        phone_number_id: phone.map(Into::into),
        wamid: wamid.into(),
        status: kind,
        timestamp,
        recipient_country: country.map(Into::into),
        recipient_hash: None,
        pricing: Some(Pricing {
            pricing_model: None,
            category: category.map(Into::into),
            pricing_type: pricing_type.map(Into::into),
            subtype: subtype.map(Into::into),
            billable: Some(true),
        }),
        errors: vec![],
        template_id: None,
    }
}

fn marketing(
    wamid: &str,
    kind: MessageStatusKind,
    ts: i64,
    country: Option<&str>,
) -> MessageStatus {
    status(
        wamid,
        kind,
        ts,
        country,
        Some("marketing"),
        Some("regular"),
        None,
        Some("2001"),
    )
}

fn envelope(ws: &str, status: &MessageStatus, id: &str) -> Envelope {
    Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        status.timestamp,
        status,
    )
    .unwrap()
    .with_id(id)
    .workspace(ws)
}

async fn setup() -> (TestApp, String) {
    let t = app();
    spend::seed_rate_cards(&t.infra).await.unwrap();
    let ws = t.sign_up().await;
    (t, ws)
}

async fn billing(t: &TestApp, ws: &str, wamid: &str) -> Option<MessageBillingRow> {
    t.db.table::<MessageBillingRow>()
        .get(&MessageBillingRow::key_of(ws, wamid))
        .await
        .unwrap()
}

async fn day(
    t: &TestApp,
    ws: &str,
    date: &str,
    dimension: &str,
    value: &str,
    currency: &str,
) -> Option<SpendDayRow> {
    t.db.table::<SpendDayRow>()
        .get(&SpendDayRow::key_of(ws, date, dimension, value, currency))
        .await
        .unwrap()
}

async fn service_month(t: &TestApp, ws: &str, phone: &str, month: &str) -> Option<ServiceMonthRow> {
    t.db.table::<ServiceMonthRow>()
        .get(&ServiceMonthRow::key_of(ws, phone, month))
        .await
        .unwrap()
}

#[tokio::test]
async fn delivered_then_read_bills_once() {
    let (t, ws) = setup().await;
    let delivered = marketing("w1", MessageStatusKind::Delivered, T0, Some("BR"));
    t.deliver(envelope(&ws, &delivered, "e1")).await.unwrap();
    let read = marketing("w1", MessageStatusKind::Read, T0 + HOUR, Some("BR"));
    t.deliver(envelope(&ws, &read, "e2")).await.unwrap();

    let row = billing(&t, &ws, "w1").await.unwrap();
    assert_eq!(
        row.outcome,
        Some(OutcomeRow::Priced {
            micros: 62_500,
            currency: "USD".into(),
            market: "Brazil".into(),
            category: "marketing".into(),
            rate_card_id: "2026-10-01.repo".into(),
        })
    );
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (
            total.micros,
            total.messages,
            total.free_messages,
            total.unpriced_messages
        ),
        (62_500, 1, 0, 0)
    );
}

#[tokio::test]
async fn a_redelivered_envelope_bills_once() {
    let (t, ws) = setup().await;
    let delivered = marketing("w1", MessageStatusKind::Delivered, T0, Some("BR"));
    let e = envelope(&ws, &delivered, "same-id");
    t.deliver(e.clone()).await.unwrap();
    t.deliver(e).await.unwrap();

    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(total.messages, 1);
    assert_eq!(total.micros, 62_500);
}

#[tokio::test]
async fn sent_then_failed_never_bills() {
    let (t, ws) = setup().await;
    let sent = marketing("w1", MessageStatusKind::Sent, T0, Some("BR"));
    t.deliver(envelope(&ws, &sent, "e1")).await.unwrap();
    let failed = marketing("w1", MessageStatusKind::Failed, T0 + HOUR, Some("BR"));
    t.deliver(envelope(&ws, &failed, "e2")).await.unwrap();

    let row = billing(&t, &ws, "w1").await.unwrap();
    assert_eq!(row.outcome, None);
    assert!(
        day(&t, &ws, "2026-12-27", "total", "", "USD")
            .await
            .is_none()
    );
}

#[tokio::test]
async fn read_without_delivered_bills_and_a_late_sent_stays_final() {
    let (t, ws) = setup().await;
    let read = marketing("w1", MessageStatusKind::Read, T0 + 2 * HOUR, Some("BR"));
    t.deliver(envelope(&ws, &read, "e-read")).await.unwrap();
    let delivered = marketing("w1", MessageStatusKind::Delivered, T0 + HOUR, Some("BR"));
    t.deliver(envelope(&ws, &delivered, "e-delivered"))
        .await
        .unwrap();
    let sent = marketing("w1", MessageStatusKind::Sent, T0, Some("BR"));
    t.deliver(envelope(&ws, &sent, "e-sent")).await.unwrap();

    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!((total.micros, total.messages), (62_500, 1));
    let row = billing(&t, &ws, "w1").await.unwrap();
    assert!(matches!(row.outcome, Some(OutcomeRow::Priced { .. })));
    assert_eq!(
        row.first_seen_at,
        T0 + 2 * HOUR,
        "state is final once billed"
    );
}

#[tokio::test]
async fn free_entry_point_is_not_billed_but_counted_free() {
    let (t, ws) = setup().await;
    let free = status(
        "w1",
        MessageStatusKind::Delivered,
        T0,
        Some("BR"),
        Some("marketing"),
        Some("free_entry_point"),
        None,
        Some("2001"),
    );
    t.deliver(envelope(&ws, &free, "e1")).await.unwrap();

    let row = billing(&t, &ws, "w1").await.unwrap();
    assert_eq!(row.outcome, Some(OutcomeRow::NotBillable));
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (
            total.micros,
            total.messages,
            total.free_messages,
            total.unpriced_messages
        ),
        (0, 1, 1, 0)
    );
}

#[tokio::test]
async fn a_not_billable_message_lands_in_its_market_from_the_rate_card() {
    let (t, ws) = setup().await;
    let free_br = status(
        "w1",
        MessageStatusKind::Delivered,
        T0,
        Some("BR"),
        Some("marketing"),
        Some("free_entry_point"),
        None,
        Some("2001"),
    );
    t.deliver(envelope(&ws, &free_br, "e1")).await.unwrap();
    let free_unknown = status(
        "w2",
        MessageStatusKind::Delivered,
        T0,
        None,
        Some("marketing"),
        Some("free_entry_point"),
        None,
        Some("2001"),
    );
    t.deliver(envelope(&ws, &free_unknown, "e2")).await.unwrap();

    let brazil = day(&t, &ws, "2026-12-27", "market", "Brazil", "USD")
        .await
        .unwrap();
    assert_eq!((brazil.messages, brazil.free_messages), (1, 1));
    let unknown = day(&t, &ws, "2026-12-27", "market", "unknown", "USD")
        .await
        .unwrap();
    assert_eq!((unknown.messages, unknown.free_messages), (1, 1));
}

#[tokio::test]
async fn service_messages_are_free_up_to_1000_then_utility_and_reset_next_month() {
    let (t, ws) = setup().await;
    for i in 0..1_000 {
        let s = status(
            &format!("svc-{i}"),
            MessageStatusKind::Delivered,
            T0 + i as i64,
            Some("BR"),
            Some("service"),
            Some("free_customer_service"),
            Some("free_tier"),
            Some("2001"),
        );
        t.deliver(envelope(&ws, &s, &format!("svc-e-{i}")))
            .await
            .unwrap();
    }
    let month = service_month(&t, &ws, "2001", "2026-12").await.unwrap();
    assert_eq!(month.count, 1_000);
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (total.micros, total.messages, total.free_messages),
        (0, 1_000, 1_000)
    );

    // 1001st Service message in the month: past the free tier, Utility rate.
    let over = status(
        "svc-1000",
        MessageStatusKind::Delivered,
        T0 + 1_000,
        Some("BR"),
        Some("service"),
        Some("free_customer_service"),
        Some("free_tier"),
        Some("2001"),
    );
    t.deliver(envelope(&ws, &over, "svc-e-1000")).await.unwrap();
    let row = billing(&t, &ws, "svc-1000").await.unwrap();
    assert_eq!(
        row.outcome,
        Some(OutcomeRow::Priced {
            micros: 6_800,
            currency: "USD".into(),
            market: "Brazil".into(),
            category: "service".into(),
            rate_card_id: "2026-10-01.repo".into(),
        })
    );
    assert_eq!(
        service_month(&t, &ws, "2001", "2026-12")
            .await
            .unwrap()
            .count,
        1_001
    );
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (total.micros, total.messages, total.free_messages),
        (6_800, 1_001, 1_000)
    );

    // New UTC month: the free tier starts again.
    let next_month = status(
        "svc-next",
        MessageStatusKind::Delivered,
        JAN_1_2027 + HOUR,
        Some("BR"),
        Some("service"),
        Some("free_customer_service"),
        Some("free_tier"),
        Some("2001"),
    );
    t.deliver(envelope(&ws, &next_month, "svc-e-next"))
        .await
        .unwrap();
    let row = billing(&t, &ws, "svc-next").await.unwrap();
    assert_eq!(
        row.outcome,
        Some(OutcomeRow::Free {
            market: Some("Brazil".into())
        })
    );
    assert_eq!(
        service_month(&t, &ws, "2001", "2027-01")
            .await
            .unwrap()
            .count,
        1
    );
    let jan = day(&t, &ws, "2027-01-01", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!((jan.micros, jan.messages, jan.free_messages), (0, 1, 1));
}

#[tokio::test]
async fn a_service_message_without_phone_number_is_past_the_free_tier() {
    let (t, ws) = setup().await;
    let s = status(
        "svc-no-phone",
        MessageStatusKind::Delivered,
        T0,
        Some("BR"),
        Some("service"),
        Some("customer_service"),
        None,
        None,
    );
    t.deliver(envelope(&ws, &s, "e1")).await.unwrap();
    let row = billing(&t, &ws, "svc-no-phone").await.unwrap();
    assert!(matches!(
        row.outcome,
        Some(OutcomeRow::Priced { micros: 6_800, .. })
    ));
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!((total.messages, total.free_messages), (1, 0));
}

#[tokio::test]
async fn unknown_country_is_unpriced_and_counted() {
    let (t, ws) = setup().await;
    let delivered = marketing("w1", MessageStatusKind::Delivered, T0, None);
    t.deliver(envelope(&ws, &delivered, "e1")).await.unwrap();

    let row = billing(&t, &ws, "w1").await.unwrap();
    assert_eq!(
        row.outcome,
        Some(OutcomeRow::Unpriced {
            reason: "unknown_country".into()
        })
    );
    let total = day(&t, &ws, "2026-12-27", "total", "", "USD")
        .await
        .unwrap();
    assert_eq!(
        (
            total.micros,
            total.messages,
            total.free_messages,
            total.unpriced_messages
        ),
        (0, 1, 0, 1)
    );
    let market = day(&t, &ws, "2026-12-27", "market", "unknown", "USD")
        .await
        .unwrap();
    assert_eq!(market.unpriced_messages, 1);
    let category = day(&t, &ws, "2026-12-27", "category", "marketing", "USD")
        .await
        .unwrap();
    assert_eq!(category.unpriced_messages, 1);
}

#[tokio::test]
async fn workspaces_are_isolated() {
    let (t, ws1) = setup().await;
    let ws2 = t.sign_up_as(CUSTOMER2).await;
    assert_ne!(ws1, ws2);

    let s1 = marketing("w1", MessageStatusKind::Delivered, T0, Some("BR"));
    t.deliver(envelope(&ws1, &s1, "e1")).await.unwrap();
    let s2 = marketing("w2", MessageStatusKind::Delivered, T0, Some("IN"));
    t.deliver(envelope(&ws2, &s2, "e2")).await.unwrap();

    let r1 = t.get(Some(CUSTOMER), "/spend/today").await;
    assert_eq!(r1.status.as_u16(), 200, "{}", r1.body);
    let b1 = json(&r1);
    assert_eq!(b1["totals"][0]["micros"], 62_500);
    let r2 = t.get(Some(CUSTOMER2), "/spend/today").await;
    let b2 = json(&r2);
    assert_eq!(b2["totals"][0]["micros"], 11_800);
    assert!(billing(&t, &ws1, "w2").await.is_none());
    assert!(billing(&t, &ws2, "w1").await.is_none());
}

#[tokio::test]
async fn a_status_without_a_workspace_is_ignored() {
    let (t, ws) = setup().await;
    let delivered = marketing("w1", MessageStatusKind::Delivered, T0, Some("BR"));
    let e = Envelope::new(
        observation::event_types::MESSAGE_STATUS,
        observation::VERSION,
        T0,
        &delivered,
    )
    .unwrap()
    .with_id("no-ws");
    t.deliver(e).await.unwrap();

    // No workspace: no state row and no spend for this Workspace (no error, no retry).
    let store = DbSpendStore::new(t.db.clone());
    assert!(store.message(&ws, "w1").await.unwrap().is_none());
    let today = json(&t.get(Some(CUSTOMER), "/spend/today").await);
    assert_eq!(today["totals"][0]["messages"], 0);
}
