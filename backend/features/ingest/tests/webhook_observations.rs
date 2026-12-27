//! Seam 1: signed Meta webhook in -> Observations published on the event
//! bus, each fact once (natural-key dedupe), whatever the payload order or
//! duplication.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::Request;
use common::{APP_SECRET, Harness, WORKSPACE_ID};
use hmac::{Hmac, Mac};
use infra_db::Query;
use infra_event_bus::{Envelope, EventBus, MemoryBus};
use infra_runtime::testing::{TestResponse, send};
use ingest::data::datasources::db_datasource::WebhookPayloadRow;
use serde_json::{Value, json};
use sha2::Sha256;
use shared_entities::observation::{
    MessageStatus, MessageStatusKind, Reclassification, TemplateCategoryUpdate, VERSION,
    event_types,
};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/meta_webhooks/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn sign(body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(APP_SECRET.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

async fn post(h: &Harness, body: &str) -> TestResponse {
    let req = Request::post(format!("/webhooks/meta/{}", h.connection_id))
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign(body.as_bytes()))
        .body(Body::from(body.to_owned()))
        .unwrap();
    send(h.app(), req).await
}

/// A `messages` webhook with the given `(wamid, status, timestamp)` statuses.
fn statuses(items: &[(&str, &str, i64)]) -> String {
    let statuses: Vec<Value> = items
        .iter()
        .map(|(wamid, status, ts)| {
            json!({ "id": wamid, "status": status, "timestamp": ts.to_string(),
                    "recipient_id": "16505551234" })
        })
        .collect();
    json!({ "object": "whatsapp_business_account", "entry": [{ "id": "102290129340398",
        "changes": [{ "field": "messages", "value": { "messaging_product": "whatsapp",
            "metadata": { "phone_number_id": "106540352242922" }, "statuses": statuses } }] }] })
    .to_string()
}

fn status_events(bus: &MemoryBus) -> Vec<(String, MessageStatusKind)> {
    bus.published_of(event_types::MESSAGE_STATUS)
        .iter()
        .map(|e| {
            let s: MessageStatus = e.decode().unwrap();
            (s.wamid, s.status)
        })
        .collect()
}

#[tokio::test]
async fn signed_status_payload_publishes_a_message_status_observation() {
    let h = Harness::new().await;

    let res = post(&h, &fixture("messages_status_sent_with_pricing")).await;

    assert_eq!(res.status, 200);
    let published = h.bus.published();
    assert_eq!(published.len(), 1);
    let e = &published[0];
    assert_eq!(e.event_type, "observation.message_status");
    assert_eq!(e.version, VERSION);
    assert_eq!(e.workspace_id.as_deref(), Some(WORKSPACE_ID));
    assert_eq!(e.connection_id.as_deref(), Some(h.connection_id.as_str()));
    assert_eq!(e.occurred_at, 1_782_460_800);
    let s: MessageStatus = e.decode().unwrap();
    // Pseudonymized: the raw wamid often embeds the recipient's number.
    assert_eq!(
        s.wamid,
        common::wamid("wamid.HBgLMTY1MDU1NTEyMzQVAgARGBI5QTNDQTVCM0Q0Q0Q2RTY3RTcA")
    );
    assert_eq!(s.status, MessageStatusKind::Sent);
    assert_eq!(s.pricing.unwrap().category.as_deref(), Some("marketing"));
}

#[tokio::test]
async fn every_fixture_kind_is_published_with_its_event_type() {
    let h = Harness::new().await;
    for name in [
        "messages_status_sent_with_pricing",
        "messages_status_delivered_and_read",
        "messages_status_failed_frequency_cap",
        "messages_status_read_without_delivered_free_tier",
        "template_category_update_impending",
        "template_category_update_applied",
        "template_category_update_applied_without_previous",
        "phone_number_quality_update",
        "message_template_quality_update",
    ] {
        assert_eq!(post(&h, &fixture(name)).await.status, 200, "{name}");
    }

    let types: Vec<String> = h
        .bus
        .published()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    let count = |t: &str| types.iter().filter(|x| *x == t).count();
    assert_eq!(count(event_types::MESSAGE_STATUS), 5);
    assert_eq!(count(event_types::TEMPLATE_CATEGORY_UPDATE), 3);
    assert_eq!(count(event_types::PHONE_QUALITY_UPDATE), 1);
    assert_eq!(count(event_types::TEMPLATE_QUALITY_UPDATE), 1);
    assert_eq!(types.len(), 10);
}

#[tokio::test]
async fn template_ids_beyond_53_bits_are_published_as_exact_strings() {
    let h = Harness::new().await;

    post(
        &h,
        &fixture("template_category_update_applied_without_previous"),
    )
    .await;

    let e = &h.bus.published_of(event_types::TEMPLATE_CATEGORY_UPDATE)[0];
    let raw: Value = serde_json::from_str(&e.to_json()).unwrap();
    assert_eq!(
        raw["payload"]["template"]["template_id"],
        json!("9007199254740993")
    );
    let u: TemplateCategoryUpdate = e.decode().unwrap();
    assert_eq!(
        u.reclassification,
        Reclassification::Applied {
            previous_category: None,
            new_category: "MARKETING".into()
        }
    );
}

#[tokio::test]
async fn impending_reclassification_is_published_as_impending() {
    let h = Harness::new().await;

    post(&h, &fixture("template_category_update_impending")).await;

    let u: TemplateCategoryUpdate = h.bus.published()[0].decode().unwrap();
    assert!(matches!(
        u.reclassification,
        Reclassification::Impending { ref correct_category, .. } if correct_category == "MARKETING"
    ));
}

#[tokio::test]
async fn same_payload_twice_publishes_once() {
    let h = Harness::new().await;
    let body = fixture("messages_status_delivered_and_read");

    assert_eq!(post(&h, &body).await.status, 200);
    assert_eq!(post(&h, &body).await.status, 200);

    assert_eq!(h.bus.published().len(), 2);
}

#[tokio::test]
async fn same_status_in_a_different_payload_is_not_published_again() {
    let h = Harness::new().await;
    post(&h, &statuses(&[("wamid.A", "sent", 10)])).await;

    // Meta re-sends `sent` (other body) together with a new `delivered`.
    let res = post(
        &h,
        &statuses(&[("wamid.A", "sent", 10), ("wamid.A", "delivered", 12)]),
    )
    .await;

    assert_eq!(res.status, 200);
    assert_eq!(
        status_events(&h.bus),
        [
            (common::wamid("wamid.A"), MessageStatusKind::Sent),
            (common::wamid("wamid.A"), MessageStatusKind::Delivered),
        ]
    );
}

#[tokio::test]
async fn duplicate_status_inside_one_payload_is_published_once() {
    let h = Harness::new().await;

    post(
        &h,
        &statuses(&[("wamid.A", "read", 12), ("wamid.A", "read", 12)]),
    )
    .await;

    assert_eq!(status_events(&h.bus).len(), 1);
}

#[tokio::test]
async fn out_of_order_statuses_are_each_published_once_in_arrival_order() {
    let h = Harness::new().await;

    // read arrives first (no delivered yet), then delivered, then sent, then read again.
    for (status, ts) in [("read", 13), ("delivered", 12), ("sent", 10), ("read", 13)] {
        assert_eq!(
            post(&h, &statuses(&[("wamid.B", status, ts)])).await.status,
            200
        );
    }

    let kinds: Vec<MessageStatusKind> = status_events(&h.bus).into_iter().map(|(_, k)| k).collect();
    assert_eq!(
        kinds,
        [
            MessageStatusKind::Read,
            MessageStatusKind::Delivered,
            MessageStatusKind::Sent
        ]
    );
}

#[tokio::test]
async fn unknown_entry_types_are_ignored_without_failing_the_webhook() {
    let h = Harness::new().await;
    let body = json!({ "object": "whatsapp_business_account", "entry": [{ "id": "1",
        "changes": [{ "field": "account_update", "value": { "event": "PARTNER_ADDED" } }] }] })
    .to_string();

    let res = post(&h, &body).await;

    assert_eq!(res.status, 200);
    assert!(h.bus.published().is_empty());
    let stored =
        h.db.table::<WebhookPayloadRow>()
            .query(Query::partition(&h.connection_id))
            .await
            .unwrap()
            .items;
    assert_eq!(stored.len(), 1);
}

#[tokio::test]
async fn non_json_body_with_valid_signature_is_accepted_and_ignored() {
    let h = Harness::new().await;

    assert_eq!(post(&h, "not json at all").await.status, 200);
    assert!(h.bus.published().is_empty());
}

/// Fails the first `failures` publishes, then forwards to a `MemoryBus`.
struct FlakyBus {
    failures: AtomicUsize,
    inner: MemoryBus,
}

#[async_trait]
impl EventBus for FlakyBus {
    async fn publish(&self, envelope: &Envelope) -> Result<(), infra_event_bus::Error> {
        if self
            .failures
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(infra_event_bus::Error::Backend("bus down".into()));
        }
        self.inner.publish(envelope).await
    }
}

#[tokio::test]
async fn bus_failure_returns_500_and_meta_retry_publishes_the_rest_once() {
    let mut h = Harness::new().await;
    let inner = MemoryBus::new();
    h.infra.bus = Arc::new(FlakyBus {
        failures: AtomicUsize::new(1),
        inner: inner.clone(),
    });
    let body = statuses(&[("wamid.C", "sent", 10), ("wamid.C", "delivered", 12)]);

    // `sent` is published, `delivered` hits the outage.
    let first = post(&h, &body).await;
    assert_eq!(first.status, 500);

    // Counted on the admin system health view.
    let health = infra_health::HealthCounters::new(h.db.clone(), h.infra.clock.clone());
    let today = &health.days(1).await.unwrap()[0];
    assert_eq!(
        today.counts.get(infra_health::counters::EVENT_ERROR),
        Some(&1)
    );

    // Meta retries the same body: not swallowed by the payload dedupe.
    let retry = post(&h, &body).await;
    assert_eq!(retry.status, 200);
    assert_eq!(
        status_events(&inner),
        [
            (common::wamid("wamid.C"), MessageStatusKind::Sent),
            (common::wamid("wamid.C"), MessageStatusKind::Delivered),
        ]
    );
}

#[tokio::test]
async fn same_fact_gets_the_same_envelope_id() {
    let h = Harness::new().await;
    post(&h, &statuses(&[("wamid.D", "sent", 10)])).await;
    let first = h.bus.published()[0].id.clone();

    let other = Harness::new().await;
    post(&other, &statuses(&[("wamid.D", "sent", 10)])).await;

    assert_eq!(other.bus.published()[0].id, first);
    assert!(!first.is_empty());
}

#[tokio::test]
async fn crash_before_publish_finishes_does_not_drop_the_meta_retry() {
    let h = Harness::new().await;
    let inner = h.bus.clone();
    inner.stall_next(1);
    let body = statuses(&[("wamid.E", "sent", 10), ("wamid.E", "delivered", 12)]);

    // The request dies while publishing (dropped future = crashed Lambda).
    let crashed =
        tokio::time::timeout(std::time::Duration::from_millis(200), post(&h, &body)).await;
    assert!(crashed.is_err());

    // Meta gets no 2xx and retries the same body: every Observation goes out.
    let retry = post(&h, &body).await;
    assert_eq!(retry.status, 200);
    assert_eq!(
        status_events(&inner),
        [
            (common::wamid("wamid.E"), MessageStatusKind::Sent),
            (common::wamid("wamid.E"), MessageStatusKind::Delivered),
        ]
    );

    // Once accepted, a further retry is a duplicate again.
    assert_eq!(post(&h, &body).await.status, 200);
    assert_eq!(inner.published().len(), 2);
}
