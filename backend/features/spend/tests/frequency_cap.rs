//! Seam 1 (ticket 33): failed statuses with error 131049 are counted per
//! WABA and 15-minute window and published as `frequency_cap.counted`.
//! Other error codes and other statuses never count; redeliveries count once.

mod common;

use common::{T0, TestApp, app};
use infra_db::{Entity, Key};
use infra_event_bus::Envelope;
use serde::{Deserialize, Serialize};
use shared_entities::frequency_cap::{self, FrequencyCapCounted};
use shared_entities::observation::{
    self, FREQUENCY_CAP_ERROR_CODE, MessageError, MessageStatus, MessageStatusKind,
};
use spend::data::frequency_cap_store::{FrequencyCapFailureRow, FrequencyCapWindowRow};
use spend::data::spend_store::MessageBillingRow;
use spend::domain::frequency_cap::FrequencyCapStore;

/// A window-count row the store cannot read back as `FrequencyCapWindowRow`
/// (it has no `waba_id`): the atomic add still works (it only touches
/// `count`), but the read after the transaction fails - the storage outage
/// between the committed marker+counter transaction and its read-back.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct UnreadableWindowRow {
    workspace_id: String,
    window_start: i64,
    count: i64,
}

impl Entity for UnreadableWindowRow {
    const TABLE: &'static str = "frequency_cap_window_count";

    fn key(&self) -> Key {
        FrequencyCapWindowRow::key_of(&self.workspace_id, "1001", self.window_start)
    }
}

/// Seeds the unreadable window row for WABA 1001 at `ts`'s window.
async fn seed_unreadable(t: &TestApp, ws: &str, ts: i64) {
    t.db.table::<UnreadableWindowRow>()
        .put(&UnreadableWindowRow {
            workspace_id: ws.to_owned(),
            window_start: frequency_cap::window_start(ts),
            count: 0,
        })
        .await
        .unwrap();
}

fn failed(wamid: &str, waba_id: &str, ts: i64, codes: &[i64]) -> MessageStatus {
    MessageStatus {
        waba_id: waba_id.into(),
        phone_number_id: Some("2001".into()),
        wamid: wamid.into(),
        status: MessageStatusKind::Failed,
        timestamp: ts,
        recipient_country: Some("BR".into()),
        recipient_hash: None,
        pricing: None,
        template_id: None,
        errors: codes
            .iter()
            .map(|code| MessageError {
                code: *code,
                title: None,
                message: None,
                details: None,
            })
            .collect(),
    }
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

async fn count(t: &TestApp, ws: &str, waba: &str, ts: i64) -> Option<i64> {
    let start = frequency_cap::window_start(ts);
    t.db.table::<FrequencyCapWindowRow>()
        .get(&FrequencyCapWindowRow::key_of(ws, waba, start))
        .await
        .unwrap()
        .map(|r| r.count)
}

fn counts(t: &TestApp) -> Vec<i64> {
    t.bus
        .published_of(frequency_cap::event_types::FREQUENCY_CAP_COUNTED)
        .iter()
        .map(|e| e.decode::<FrequencyCapCounted>().unwrap().count)
        .collect()
}

#[tokio::test]
async fn only_failed_statuses_with_131049_count_and_twenty_reach_twenty() {
    let (t, ws) = setup().await;
    for i in 0..20 {
        let s = failed(
            &format!("w{i}"),
            "1001",
            T0 + i,
            &[FREQUENCY_CAP_ERROR_CODE],
        );
        t.deliver(envelope(&ws, &s, &format!("e{i}")))
            .await
            .unwrap();
    }
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(20));
    let published = counts(&t);
    assert_eq!(published.len(), 20);
    assert_eq!(published, (1..=20).collect::<Vec<_>>());
    let last = t
        .bus
        .published_of(frequency_cap::event_types::FREQUENCY_CAP_COUNTED)
        .pop()
        .unwrap();
    let payload: FrequencyCapCounted = last.decode().unwrap();
    assert_eq!(payload.window_start, T0);
    assert_eq!(payload.window_minutes, 15);
    assert_eq!(payload.count, 20);

    // Another error code, a delivered status, and an old sent status never count.
    for (i, s) in [
        failed("other-code", "1001", T0 + 30, &[131000]),
        failed("no-errors", "1001", T0 + 31, &[]),
        MessageStatus {
            status: MessageStatusKind::Delivered,
            ..failed(
                "delivered-cap",
                "1001",
                T0 + 32,
                &[FREQUENCY_CAP_ERROR_CODE],
            )
        },
    ]
    .into_iter()
    .enumerate()
    {
        t.deliver(envelope(&ws, &s, &format!("x{i}")))
            .await
            .unwrap();
    }
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(20));
    assert_eq!(counts(&t).len(), 20);
}

#[tokio::test]
async fn a_redelivered_status_counts_once() {
    let (t, ws) = setup().await;
    let s = failed("w1", "1001", T0, &[FREQUENCY_CAP_ERROR_CODE]);
    let e = envelope(&ws, &s, "same-id");
    t.deliver(e.clone()).await.unwrap();
    t.deliver(e).await.unwrap();
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(1));
    assert_eq!(counts(&t), vec![1]);
    // The billing state still exists (not double counted elsewhere either).
    assert!(
        t.db.table::<MessageBillingRow>()
            .get(&MessageBillingRow::key_of(&ws, "w1"))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn windows_reset_and_wabas_are_isolated() {
    let (t, ws) = setup().await;
    for i in 0..5 {
        let s = failed(
            &format!("a{i}"),
            "1001",
            T0 + i,
            &[FREQUENCY_CAP_ERROR_CODE],
        );
        t.deliver(envelope(&ws, &s, &format!("a{i}")))
            .await
            .unwrap();
    }
    for i in 0..3 {
        let s = failed(
            &format!("b{i}"),
            "1002",
            T0 + i,
            &[FREQUENCY_CAP_ERROR_CODE],
        );
        t.deliver(envelope(&ws, &s, &format!("b{i}")))
            .await
            .unwrap();
    }
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(5));
    assert_eq!(count(&t, &ws, "1002", T0).await, Some(3));

    // First status of the next 15-minute bucket starts at 1.
    let next = T0 + frequency_cap::WINDOW_SECONDS;
    let s = failed("c1", "1001", next, &[FREQUENCY_CAP_ERROR_CODE]);
    t.deliver(envelope(&ws, &s, "c1")).await.unwrap();
    assert_eq!(count(&t, &ws, "1001", next).await, Some(1));
    assert_eq!(counts(&t).last().copied(), Some(1));
}

#[tokio::test]
async fn a_failed_publish_is_skipped_and_a_retry_counts_again() {
    let (t, ws) = setup().await;
    t.bus.fail_next(1);
    let s = failed("w1", "1001", T0, &[FREQUENCY_CAP_ERROR_CODE]);
    // Best-effort (review W4): the billing write committed, so a publish
    // failure never fails the handler. The marker is released, so a
    // redelivered status counts this message again.
    t.deliver(envelope(&ws, &s, "e1")).await.unwrap();
    assert!(counts(&t).is_empty());
    // The redelivery counts and publishes. The window counter kept the first
    // count, so the message is counted twice - accepted inflation (issue 33).
    t.deliver(envelope(&ws, &s, "e1")).await.unwrap();
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(2));
    assert_eq!(counts(&t), vec![2]);
    // The billing state exists either way.
    assert!(
        t.db.table::<MessageBillingRow>()
            .get(&MessageBillingRow::key_of(&ws, "w1"))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_failed_read_back_releases_the_marker_so_a_retry_counts_and_publishes() {
    let (t, ws) = setup().await;
    seed_unreadable(&t, &ws, T0).await;
    let s = failed("w1", "1001", T0, &[FREQUENCY_CAP_ERROR_CODE]);
    // The marker+counter transaction commits, but the read-back fails
    // (review W1): the marker must be released, not kept, and the handler
    // still succeeds (best-effort, review W4).
    t.deliver(envelope(&ws, &s, "e1")).await.unwrap();
    assert!(counts(&t).is_empty());
    assert!(
        t.db.table::<FrequencyCapFailureRow>()
            .get(&FrequencyCapFailureRow::key_of(&ws, "w1"))
            .await
            .unwrap()
            .is_none(),
        "the marker was released after the failed read-back"
    );
    // The outage was transient: the row is readable again (with the count
    // the transaction left). The redelivered status counts this message
    // again - twice in total, accepted inflation (issue 33) - and publishes.
    t.db.table::<FrequencyCapWindowRow>()
        .put(&FrequencyCapWindowRow {
            workspace_id: ws.clone(),
            waba_id: "1001".into(),
            window_start: frequency_cap::window_start(T0),
            count: 1,
        })
        .await
        .unwrap();
    t.deliver(envelope(&ws, &s, "e1")).await.unwrap();
    assert_eq!(count(&t, &ws, "1001", T0).await, Some(2));
    assert_eq!(counts(&t), vec![2]);
}

#[tokio::test]
async fn a_persistent_counting_failure_never_fails_the_billing_handler() {
    let (t, ws) = setup().await;
    // The counting path fails on every status (the read-back never
    // recovers). Core billing still commits, the handler never errors, so
    // SNS does not retry or DLQ billing events behind the advisory counter
    // (review W4). Trade-off: these counts are missed (issue 33).
    seed_unreadable(&t, &ws, T0).await;
    for i in 0..20 {
        let s = failed(
            &format!("w{i}"),
            "1001",
            T0 + i,
            &[FREQUENCY_CAP_ERROR_CODE],
        );
        t.deliver(envelope(&ws, &s, &format!("e{i}")))
            .await
            .unwrap();
    }
    assert!(counts(&t).is_empty());
    for i in 0..20 {
        assert!(
            t.db.table::<MessageBillingRow>()
                .get(&MessageBillingRow::key_of(&ws, &format!("w{i}")))
                .await
                .unwrap()
                .is_some(),
            "billing state of w{i} committed"
        );
    }
}

#[tokio::test]
async fn store_marks_a_failure_only_once() {
    let clock = std::sync::Arc::new(infra_clock::FakeClock::at(T0));
    let db = infra_db::Db::memory().with_clock(clock);
    let store = spend::data::frequency_cap_store::DbFrequencyCapStore::new(db);
    let first = store
        .count_failure("ws", "waba", "wamid", T0)
        .await
        .unwrap();
    assert_eq!(first, Some(1));
    let again = store
        .count_failure("ws", "waba", "wamid", T0)
        .await
        .unwrap();
    assert_eq!(again, None);
    let other = store
        .count_failure("ws", "waba", "wamid2", T0)
        .await
        .unwrap();
    assert_eq!(other, Some(2));
}
