//! Seam 1: `ingest`'s `observation.template_category_update` (webhooks)
//! and `observation.template_state` (polls) feed the same Template state.
//! Webhook then poll of one fact: one category Observation, one
//! `reclassification.detected` (first writer wins); a fact only the Safety
//! Poll saw (webhook missed) still raises its signal.

mod common;

use common::{T0, TestApp, app_with_flags, product_flags};
use infra_db::Query;
use infra_event_bus::Envelope;
use serde::Serialize;
use serde_json::json;
use shared_entities::flag_catalog::TEMPLATE_MONITORING;
use shared_entities::observation::{
    self, Reclassification, TemplateCategoryUpdate, TemplateRef, TemplateState,
};
use shared_entities::reclassification::{
    ReclassificationDetected, ReclassificationKind, event_types,
};
use templates::data::datasources::template_state_datasource::TemplateObservationRow;

const HOUR: i64 = 3600;
const WABA: &str = "1001";
const ORDER: &str = "9007199254740993";

fn template() -> TemplateRef {
    TemplateRef {
        waba_id: WABA.into(),
        template_id: ORDER.into(),
        name: Some("order_update".into()),
        language: Some("en_US".into()),
    }
}

fn polled(category: &str, correct: Option<&str>, at: i64) -> TemplateState {
    TemplateState {
        template: template(),
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: correct.map(Into::into),
        previous_category: None,
        components: Some(json!([{"type": "BODY", "text": "Order {{1}} shipped"}]).to_string()),
        content_sha256: "sha-order".into(),
        observed_at: at,
    }
}

fn pushed(at: i64) -> TemplateCategoryUpdate {
    TemplateCategoryUpdate {
        template: template(),
        observed_at: at,
        reclassification: Reclassification::Impending {
            current_category: "UTILITY".into(),
            correct_category: "MARKETING".into(),
            applies_at: Some(at + 24 * HOUR),
        },
    }
}

fn envelope<T: Serialize>(ws: &str, event_type: &str, id: &str, at: i64, payload: &T) -> Envelope {
    Envelope::new(event_type, observation::VERSION, at, payload)
        .unwrap()
        .with_id(id)
        .workspace(ws)
        .connection("conn-1")
}

fn poll_envelope(ws: &str, s: &TemplateState) -> Envelope {
    envelope(
        ws,
        observation::event_types::TEMPLATE_STATE,
        &format!("poll-{}", s.observed_at),
        s.observed_at,
        s,
    )
}

fn webhook_envelope(ws: &str, u: &TemplateCategoryUpdate) -> Envelope {
    envelope(
        ws,
        observation::event_types::TEMPLATE_CATEGORY_UPDATE,
        &format!("webhook-{}", u.observed_at),
        u.observed_at,
        u,
    )
}

fn signals(app: &TestApp) -> Vec<(String, ReclassificationDetected)> {
    app.bus
        .published_of(event_types::RECLASSIFICATION_DETECTED)
        .into_iter()
        .map(|e| (e.id.clone(), e.decode().unwrap()))
        .collect()
}

async fn observations(app: &TestApp, ws: &str) -> Vec<TemplateObservationRow> {
    app.db
        .table::<TemplateObservationRow>()
        .query(Query::partition(ws))
        .await
        .unwrap()
        .items
}

async fn known() -> (TestApp, String) {
    let app = app_with_flags(None, true, product_flags());
    let ws = app.sign_up().await;
    app.deliver(poll_envelope(&ws, &polled("UTILITY", None, T0)))
        .await
        .unwrap();
    (app, ws)
}

#[tokio::test]
async fn webhook_then_poll_is_one_observation_and_one_signal() {
    let (app, ws) = known().await;
    app.deliver(webhook_envelope(&ws, &pushed(T0 + HOUR)))
        .await
        .unwrap();
    // SNS redelivery of the webhook, then the Safety Poll reads the same fact.
    app.deliver(webhook_envelope(&ws, &pushed(T0 + HOUR)))
        .await
        .unwrap();
    app.deliver(poll_envelope(
        &ws,
        &polled("UTILITY", Some("MARKETING"), T0 + 2 * HOUR),
    ))
    .await
    .unwrap();

    let s = signals(&app);
    assert_eq!(s.len(), 1, "no double Alert");
    let (_, signal) = &s[0];
    assert_eq!(signal.kind, ReclassificationKind::Impending);
    assert_eq!(signal.template_id, ORDER, "Meta ids stay strings");
    assert_eq!(signal.from_category.as_deref(), Some("UTILITY"));
    assert_eq!(signal.to_category, "MARKETING");
    assert_eq!(signal.applies_at, Some(T0 + 25 * HOUR));
    assert_eq!(signal.detected_at, T0 + HOUR, "the webhook was first");

    let rows = observations(&app, &ws).await;
    let impending: Vec<_> = rows
        .iter()
        .filter(|r| r.correct_category.as_deref() == Some("MARKETING"))
        .collect();
    assert_eq!(impending.len(), 1, "one category Observation");
    assert_eq!(impending[0].observed_at, T0 + HOUR, "first writer wins");

    // The flagged view shows it, with the poll's status still there.
    let flagged = app
        .get("/templates/catalog?flagged=true", Some(common::CUSTOMER))
        .await;
    assert_eq!(flagged.status, 200, "{}", flagged.body);
    let list = flagged.body["templates"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], ORDER);
}

#[tokio::test]
async fn a_fact_only_the_safety_poll_saw_still_raises_its_signal() {
    let (app, ws) = known().await;
    // No webhook came; the daily Safety Poll reads the announcement.
    app.deliver(poll_envelope(
        &ws,
        &polled("UTILITY", Some("MARKETING"), T0 + 24 * HOUR),
    ))
    .await
    .unwrap();
    let s = signals(&app);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].1.kind, ReclassificationKind::Impending);
    // A late webhook of the same fact adds nothing.
    app.deliver(webhook_envelope(&ws, &pushed(T0 + 23 * HOUR)))
        .await
        .unwrap();
    app.deliver(webhook_envelope(&ws, &pushed(T0 + 25 * HOUR)))
        .await
        .unwrap();
    assert_eq!(signals(&app).len(), 1);
}

#[tokio::test]
async fn category_webhooks_are_ignored_while_monitoring_is_off() {
    let app = app_with_flags(None, true, product_flags());
    let ws = app.sign_up().await;
    app.set_flag(TEMPLATE_MONITORING, Some(&ws), Some(false))
        .await;
    app.deliver(webhook_envelope(&ws, &pushed(T0)))
        .await
        .unwrap();
    assert!(signals(&app).is_empty());
    assert!(observations(&app, &ws).await.is_empty());
}
