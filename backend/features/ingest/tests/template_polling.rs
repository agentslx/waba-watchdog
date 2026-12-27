//! Seam 1: scheduled Template polling against the fake Meta Graph server.
//! The schedule loops over every connected WABA (declared index, no scan),
//! reads its Templates and publishes each new state once as
//! `observation.template_state` (natural key incl. category and
//! `correct_category`); `templates` owns the state. Daily job always runs,
//! the month-end job only in the last 5 days of the month.

mod common;

use common::connections::{ANN, BEN, BEN_META_TOKEN, ConnectionsApp, META_TOKEN, T0, WABA, WABA_2};
use infra_health::{HealthCounters, counters};
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use serde_json::json;
use shared_entities::flag_catalog::TEMPLATE_MONITORING;
use shared_entities::observation::{TemplateState, event_types};

const DAY: i64 = 86_400;
/// 2027-01-29T03:00:00Z: in the last 5 days of January.
const JAN_29: i64 = T0 + 28 * DAY - 7 * 3600;
/// 2027-01-26T03:00:00Z: 6 days before the end of January.
const JAN_26: i64 = T0 + 25 * DAY - 7 * 3600;

fn lambda(app: &ConnectionsApp) -> App {
    App::new("ingest", app.app()).on_schedule(ingest::jobs(&app.infra))
}

async fn run(app: &ConnectionsApp, job: &str) {
    invoke_lambda(&lambda(app), schedule_event(job))
        .await
        .expect("job runs");
}

fn states(app: &ConnectionsApp) -> Vec<TemplateState> {
    app.bus
        .published_of(event_types::TEMPLATE_STATE)
        .iter()
        .map(|e| e.decode::<TemplateState>().unwrap())
        .collect()
}

fn template_polls(app: &ConnectionsApp) -> usize {
    app.meta
        .requests()
        .iter()
        .filter(|p| p.ends_with("/message_templates"))
        .count()
}

#[tokio::test]
async fn connect_publishes_discovered_templates_with_their_state() {
    let app = ConnectionsApp::new().await;
    app.meta.update_template(
        WABA,
        "3001",
        json!({"components": [{"type": "BODY", "text": "Order {{1}} shipped"}]}),
    );
    app.workspace_of(ANN).await;
    assert_eq!(app.connect(ANN, META_TOKEN).await.status, 201);

    let states = states(&app);
    assert_eq!(states.len(), 3);
    let order = states
        .iter()
        .find(|s| s.template.template_id == "3001")
        .unwrap();
    assert_eq!(order.template.waba_id, WABA, "Meta ids stay strings");
    assert_eq!(order.category.as_deref(), Some("UTILITY"));
    assert_eq!(order.observed_at, T0);
    assert!(
        order
            .components
            .as_deref()
            .unwrap()
            .contains("Order {{1}} shipped")
    );
    assert_eq!(order.content_sha256.len(), 64);
}

#[tokio::test]
async fn daily_poll_publishes_only_changed_templates() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.connect(ANN, META_TOKEN).await;
    let ws_events = app.bus.published_of(event_types::TEMPLATE_STATE).len();
    assert_eq!(ws_events, 3);

    // Nothing changed on Meta: the poll reads, publishes nothing new.
    app.clock.advance(DAY);
    run(&app, "poll-templates").await;
    assert_eq!(template_polls(&app), 2, "discovery + one poll");
    assert_eq!(states(&app).len(), 3);

    // Meta announces a Reclassification: only that Template's new state.
    app.meta
        .update_template(WABA, "3001", json!({"correct_category": "MARKETING"}));
    app.clock.advance(DAY);
    run(&app, "poll-templates").await;
    let all = states(&app);
    assert_eq!(all.len(), 4);
    let new = &all[3];
    assert_eq!(new.template.template_id, "3001");
    assert_eq!(new.category.as_deref(), Some("UTILITY"));
    assert_eq!(new.correct_category.as_deref(), Some("MARKETING"));
    assert_eq!(new.observed_at, T0 + 2 * DAY);

    // A run that fires twice publishes nothing twice.
    run(&app, "poll-templates").await;
    assert_eq!(states(&app).len(), 4);
}

#[tokio::test]
async fn month_end_job_polls_only_in_the_last_five_days() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.connect(ANN, META_TOKEN).await;
    let before = template_polls(&app);

    app.clock.set(JAN_26);
    run(&app, "poll-templates-month-end").await;
    assert_eq!(template_polls(&app), before, "not in the last 5 days");

    app.clock.set(JAN_29);
    run(&app, "poll-templates-month-end").await;
    assert_eq!(template_polls(&app), before + 1);

    // The daily job always polls.
    app.clock.set(JAN_26);
    run(&app, "poll-templates").await;
    assert_eq!(template_polls(&app), before + 2);
}

#[tokio::test]
async fn flag_off_skips_the_workspace_without_calling_meta() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    app.set_flag(TEMPLATE_MONITORING, Some(&ws), Some(false))
        .await;
    app.connect(ANN, META_TOKEN).await;
    assert!(states(&app).is_empty(), "connect publishes nothing either");
    let before = template_polls(&app);

    run(&app, "poll-templates").await;
    assert_eq!(template_polls(&app), before);
    assert!(states(&app).is_empty());
}

#[tokio::test]
async fn a_failing_waba_is_counted_and_the_others_still_polled() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.workspace_of(BEN).await;
    app.connect(ANN, META_TOKEN).await;
    let res = app
        .call(
            "POST",
            "/connections",
            Some(BEN),
            Some(json!({"system_user_token": BEN_META_TOKEN, "waba_id": WABA_2})),
        )
        .await;
    assert_eq!(res.status, 201, "{}", res.raw);
    app.meta.add_waba(
        infra_meta_graph::fake::FakeWaba::new(WABA_2, "Acme Brasil", "BRL")
            .template("3101", "pedido", "pt_BR", "APPROVED", "UTILITY"),
    );
    app.meta.revoke_token(META_TOKEN);

    run(&app, "poll-templates").await;
    let polled: Vec<_> = states(&app)
        .into_iter()
        .filter(|s| s.template.waba_id == WABA_2)
        .collect();
    assert_eq!(polled.len(), 1);
    assert_eq!(polled[0].template.template_id, "3101");
    let health = HealthCounters::new(app.db.clone(), app.infra.clock.clone());
    let today = &health.days(1).await.unwrap()[0];
    assert_eq!(today.count(counters::POLL_ERROR), 1);
}

/// The Template poll's WABA health (ticket 21): `health` of Ann's first WABA.
async fn waba_health(app: &ConnectionsApp) -> serde_json::Value {
    let res = app.list(ANN).await;
    assert_eq!(res.status, 200, "{}", res.raw);
    res.body["connections"][0]["wabas"][0]["health"].clone()
}

#[tokio::test]
async fn each_poll_records_the_waba_health() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.connect(ANN, META_TOKEN).await;

    app.clock.advance(DAY);
    run(&app, "poll-templates").await;
    let health = waba_health(&app).await;
    assert_eq!(health["last_poll_at"], T0 + DAY);
    assert_eq!(health["last_error"], serde_json::Value::Null);
    assert_eq!(health["state"], "healthy");

    app.clock.advance(DAY);
    app.meta.revoke_token(META_TOKEN);
    run(&app, "poll-templates").await;
    let health = waba_health(&app).await;
    assert_eq!(health["last_poll_at"], T0 + DAY, "a failed poll is no poll");
    assert_eq!(health["last_error"]["code"], "token_rejected");
    assert_eq!(health["last_error"]["at"], T0 + 2 * DAY);
    assert_eq!(health["state"], "failing");
}

#[tokio::test]
async fn unknown_jobs_are_ignored() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.connect(ANN, META_TOKEN).await;
    let before = template_polls(&app);
    run(&app, "something-else").await;
    assert_eq!(template_polls(&app), before);
}
