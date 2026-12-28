//! Seam 1: Phone Number Quality Rating monitoring (ticket 27) against the
//! fake Meta server. The hourly `poll-quality` job reads every WABA's Phone
//! Numbers, stores the rating per Phone Number and publishes
//! `phone_quality.changed` on a downgrade or a recovery; Meta's
//! `phone_number_quality_update` webhook is published once as an
//! Observation and makes `ingest` re-read the WABA at once; routine runs
//! skip push-mode WABAs that quality webhooks cover, the 04:00 UTC run (the
//! Safety Poll) never does.
//!
//! Webhook payloads follow Meta's webhook reference (`event`,
//! `display_phone_number`, `current_limit`, no rating): not verified live.

mod common;

use common::connections::{
    ANN, ConnectionsApp, META_APP_ID, META_APP_SECRET, META_TOKEN, T0, WABA,
};
use infra_db::{Key, Query};
use infra_event_bus::Filter;
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use ingest::data::datasources::db_datasource::{CoverageMarkRow, WabaPhoneNumberRow};
use serde_json::{Value, json};
use shared_entities::flag_catalog::QUALITY_MONITORING;
use shared_entities::observation::{PhoneQualityUpdate, event_types};
use shared_entities::phone_quality::{self, PhoneQualityChanged, QualityChangeKind, QualityRating};

const HOUR: i64 = 3600;
/// T0 is 10:00 UTC: a routine run. 04:00 UTC next day: the Safety Poll.
const SAFETY_AT: i64 = T0 + 18 * HOUR;
const JOB: &str = "poll-quality";

async fn run(app: &ConnectionsApp) {
    let lambda = App::new("ingest", app.app()).on_schedule(ingest::jobs(&app.infra));
    invoke_lambda(&lambda, schedule_event(JOB))
        .await
        .expect("job runs");
}

fn phone_reads(app: &ConnectionsApp) -> usize {
    app.meta
        .requests()
        .iter()
        .filter(|p| p.ends_with("/phone_numbers"))
        .count()
}

fn changes(app: &ConnectionsApp) -> Vec<(String, PhoneQualityChanged)> {
    app.bus
        .published_of(phone_quality::event_types::PHONE_QUALITY_CHANGED)
        .iter()
        .map(|e| (e.id.clone(), e.decode().unwrap()))
        .collect()
}

async fn phone_row(app: &ConnectionsApp, phone: &str) -> WabaPhoneNumberRow {
    app.db
        .table::<WabaPhoneNumberRow>()
        .get(&Key::new(WABA, phone))
        .await
        .unwrap()
        .expect("phone row")
}

async fn polling(app: &ConnectionsApp) -> String {
    app.workspace_of(ANN).await;
    let res = app.connect(ANN, META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    res.body["connection"]["id"].as_str().unwrap().to_owned()
}

async fn webhook_mode(app: &ConnectionsApp) -> String {
    let id = polling(app).await;
    let res = app
        .call(
            "PUT",
            &format!("/connections/{id}/webhook"),
            Some(ANN),
            Some(json!({ "app_id": META_APP_ID, "app_secret": META_APP_SECRET })),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    id
}

/// Meta's `phone_number_quality_update` (shape from Meta's webhook
/// reference; carries no rating).
fn quality_body(event: &str, time: i64) -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": WABA,
            "time": time,
            "changes": [{
                "field": "phone_number_quality_update",
                "value": {
                    "display_phone_number": "15550100",
                    "event": event,
                    "current_limit": "TIER_1K"
                }
            }]
        }]
    })
    .to_string()
}

fn phone_json(list: &Value, id: &str) -> Value {
    list["connections"][0]["wabas"][0]["phone_numbers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .cloned()
        .expect("phone in list")
}

#[tokio::test]
async fn the_hourly_poll_publishes_a_downgrade_and_a_recovery_once() {
    let app = ConnectionsApp::new().await;
    polling(&app).await;
    let ws = app.workspace_of(ANN).await;

    // First run: 2002 was already YELLOW at connect (shown, not delivered).
    app.clock.set(T0 + HOUR);
    run(&app).await;
    let first = changes(&app);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].1.phone_number_id, "2002");
    assert_eq!(first[0].1.kind, QualityChangeKind::Downgrade);
    assert_eq!(first[0].1.to_rating, QualityRating::Yellow);
    assert_eq!(first[0].1.from_rating, None);
    assert!(first[0].1.first_seen);

    // Nothing new: nothing published.
    app.clock.set(T0 + 2 * HOUR);
    run(&app).await;
    assert_eq!(changes(&app).len(), 1);

    // Meta lowers 2001 to RED.
    app.meta
        .update_phone(WABA, "2001", json!({ "quality_rating": "RED" }));
    app.clock.set(T0 + 3 * HOUR);
    run(&app).await;
    run(&app).await;
    let all = changes(&app);
    assert_eq!(all.len(), 2, "one signal per change");
    let (id, down) = &all[1];
    assert_eq!(id, &format!("phone_quality:{ws}:2001:2"));
    assert_eq!(down.workspace_id, ws);
    assert_eq!(down.waba_id, WABA);
    assert_eq!(down.kind, QualityChangeKind::Downgrade);
    assert_eq!(down.from_rating, Some(QualityRating::Green));
    assert_eq!(down.to_rating, QualityRating::Red);
    assert_eq!(down.display_phone_number.as_deref(), Some("+1 555-0100"));
    assert!(!down.first_seen);

    // The app shows the stored rating per Phone Number.
    let list = app.list(ANN).await;
    let p = phone_json(&list.body, "2001");
    assert_eq!(p["quality_rating"], "RED");
    assert_eq!(p["quality_changed_at"], T0 + 3 * HOUR);
    assert_eq!(p["quality_checked_at"], T0 + 3 * HOUR);

    // Back to GREEN: a recovery.
    app.meta
        .update_phone(WABA, "2001", json!({ "quality_rating": "GREEN" }));
    app.clock.set(T0 + 4 * HOUR);
    run(&app).await;
    let all = changes(&app);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].1.kind, QualityChangeKind::Recovery);
    assert_eq!(all[2].1.from_rating, Some(QualityRating::Red));
    assert_eq!(all[2].1.to_rating, QualityRating::Green);
    let row = phone_row(&app, "2001").await;
    assert_eq!(row.quality_revision, 3);
    assert_eq!(row.quality_checked_at, Some(T0 + 4 * HOUR));
}

#[tokio::test]
async fn unknown_keeps_the_last_known_rating() {
    let app = ConnectionsApp::new().await;
    polling(&app).await;
    app.clock.set(T0 + HOUR);
    run(&app).await;
    let before = changes(&app).len();
    app.meta
        .update_phone(WABA, "2001", json!({ "quality_rating": "UNKNOWN" }));
    run(&app).await;
    assert_eq!(changes(&app).len(), before, "UNKNOWN is not a downgrade");
    app.meta
        .update_phone(WABA, "2001", json!({ "quality_rating": "YELLOW" }));
    run(&app).await;
    let last = changes(&app).pop().unwrap().1;
    assert_eq!(last.kind, QualityChangeKind::Downgrade);
    assert_eq!(last.from_rating, Some(QualityRating::Green));
}

#[tokio::test]
async fn a_meta_failure_records_a_health_issue_and_publishes_nothing() {
    let app = ConnectionsApp::new().await;
    polling(&app).await;
    app.meta.revoke_token(META_TOKEN);
    app.clock.set(T0 + HOUR);
    run(&app).await;
    assert!(changes(&app).is_empty());
    let list = app.list(ANN).await;
    let health = &list.body["connections"][0]["wabas"][0]["health"];
    assert_eq!(health["last_error"]["code"], "token_rejected", "{health}");
}

#[tokio::test]
async fn the_flag_off_means_no_meta_call() {
    let app = ConnectionsApp::new().await;
    polling(&app).await;
    let ws = app.workspace_of(ANN).await;
    app.set_flag(QUALITY_MONITORING, Some(&ws), Some(false))
        .await;
    let before = phone_reads(&app);
    app.clock.set(T0 + HOUR);
    run(&app).await;
    assert_eq!(phone_reads(&app), before);
    assert!(changes(&app).is_empty());
}

#[tokio::test]
async fn a_quality_webhook_is_one_observation_and_refreshes_the_rating_at_once() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app).await;
    // First assessment happened (a poll), so the next change is a real one.
    app.clock.set(T0 + HOUR);
    run(&app).await;
    let before = changes(&app).len();
    // ingest consumes its own Observation (SNS in AWS; inline here).
    app.bus.subscribe(
        Filter::event_types([event_types::PHONE_QUALITY_UPDATE]),
        ingest::events(&app.infra),
    );

    app.meta
        .update_phone(WABA, "2001", json!({ "quality_rating": "YELLOW" }));
    app.clock.set(T0 + 2 * HOUR);
    let body = quality_body("FLAGGED", T0 + 2 * HOUR - 60);
    assert_eq!(app.post_webhook(&id, &body, META_APP_SECRET).await, 200);
    assert_eq!(app.post_webhook(&id, &body, META_APP_SECRET).await, 200);

    let updates: Vec<PhoneQualityUpdate> = app
        .bus
        .published_of(event_types::PHONE_QUALITY_UPDATE)
        .iter()
        .map(|e| e.decode().unwrap())
        .collect();
    assert_eq!(updates.len(), 1, "Meta's retry is not a second fact");
    assert_eq!(updates[0].event, "FLAGGED");
    assert_eq!(updates[0].waba_id, WABA);

    let all = changes(&app);
    assert_eq!(all.len(), before + 1, "refreshed at once: {all:?}");
    let down = &all.last().unwrap().1;
    assert_eq!(down.phone_number_id, "2001");
    assert_eq!(down.to_rating, QualityRating::Yellow);

    // The next poll finds nothing new: one signal for one change.
    app.clock.set(T0 + 3 * HOUR);
    let lambda = App::new("ingest", app.app()).on_schedule(ingest::jobs(&app.infra));
    invoke_lambda(&lambda, schedule_event(JOB)).await.unwrap();
    assert_eq!(changes(&app).len(), before + 1);

    let marks: Vec<CoverageMarkRow> = app
        .db
        .table::<CoverageMarkRow>()
        .query(Query::partition(WABA))
        .await
        .unwrap()
        .items;
    let push = marks
        .iter()
        .find(|m| m.kind == "phone_quality" && m.writer == "push")
        .expect("push mark");
    assert_eq!(push.last_event_at, Some(T0 + 2 * HOUR - 60));
}

#[tokio::test]
async fn routine_runs_skip_a_covered_webhook_waba_and_the_safety_poll_runs() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app).await;
    app.clock.set(T0 + HOUR);
    app.post_webhook(
        &id,
        &quality_body("UNFLAGGED", T0 + HOUR - 60),
        META_APP_SECRET,
    )
    .await;
    let before = phone_reads(&app);

    app.clock.set(T0 + 2 * HOUR);
    run(&app).await;
    assert_eq!(phone_reads(&app), before, "covered: no Meta call");

    app.clock.set(SAFETY_AT);
    run(&app).await;
    assert_eq!(phone_reads(&app), before + 1, "Safety Poll never skipped");

    // Covered again after the Safety Poll.
    app.clock.set(SAFETY_AT + HOUR);
    run(&app).await;
    assert_eq!(phone_reads(&app), before + 1);
}

#[tokio::test]
async fn a_polling_waba_is_read_every_hour() {
    let app = ConnectionsApp::new().await;
    polling(&app).await;
    let before = phone_reads(&app);
    for h in 1..=3 {
        app.clock.set(T0 + h * HOUR);
        run(&app).await;
    }
    assert_eq!(phone_reads(&app), before + 3);
}

#[tokio::test]
async fn a_webhook_waba_without_quality_events_is_still_polled() {
    let app = ConnectionsApp::new().await;
    webhook_mode(&app).await;
    let before = phone_reads(&app);
    app.clock.set(T0 + HOUR);
    run(&app).await;
    assert_eq!(phone_reads(&app), before + 1, "no proof of coverage");
}
