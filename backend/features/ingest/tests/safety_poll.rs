//! Seam 1: `template_category_update` webhooks, the Coverage Watermark and
//! the Safety Poll, against the fake Meta server. A category webhook is
//! published as an Observation once and advances the watermark of its
//! (WABA, `template_category`); a routine poll (month-end, every 6h) skips
//! a push-mode WABA that webhooks cover; the daily Safety Poll always reads
//! every WABA, so a webhook Meta never delivered is still caught.

mod common;

use common::connections::{
    ANN, ConnectionsApp, META_APP_ID, META_APP_SECRET, META_TOKEN, PRODUCT_APP_ID,
    PRODUCT_APP_SECRET, T0, WABA,
};
use infra_db::Query;
use infra_meta_graph::fake::FakeToken;
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use ingest::data::datasources::db_datasource::CoverageMarkRow;
use serde_json::{Value, json};
use shared_entities::flag_catalog::TECH_PROVIDER;
use shared_entities::observation::{
    Reclassification, TemplateCategoryUpdate, TemplateState, event_types,
};

const DAY: i64 = 86_400;
const HOUR: i64 = 3600;
/// 2027-01-29T03:00:00Z: in the last 5 days of January.
const JAN_29: i64 = T0 + 28 * DAY - 7 * HOUR;

const SAFETY: &str = "poll-templates";
const ROUTINE: &str = "poll-templates-month-end";

async fn run(app: &ConnectionsApp, job: &str) {
    let lambda = App::new("ingest", app.app()).on_schedule(ingest::jobs(&app.infra));
    invoke_lambda(&lambda, schedule_event(job))
        .await
        .expect("job runs");
}

fn template_polls(app: &ConnectionsApp) -> usize {
    app.meta
        .requests()
        .iter()
        .filter(|p| p.ends_with("/message_templates"))
        .count()
}

fn states(app: &ConnectionsApp) -> Vec<TemplateState> {
    app.bus
        .published_of(event_types::TEMPLATE_STATE)
        .iter()
        .map(|e| e.decode().unwrap())
        .collect()
}

fn category_updates(app: &ConnectionsApp) -> Vec<TemplateCategoryUpdate> {
    app.bus
        .published_of(event_types::TEMPLATE_CATEGORY_UPDATE)
        .iter()
        .map(|e| e.decode().unwrap())
        .collect()
}

/// Meta's `template_category_update` (impending variant: `new_category` is
/// the current Category). Shape from Meta's webhook reference.
fn impending_body(time: i64) -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": WABA,
            "time": time,
            "changes": [{
                "field": "template_category_update",
                "value": {
                    "message_template_id": 3001,
                    "message_template_name": "order_update",
                    "message_template_language": "en_US",
                    "new_category": "UTILITY",
                    "correct_category": "MARKETING",
                    "category_update_timestamp": time + DAY
                }
            }]
        }]
    })
    .to_string()
}

/// Any other webhook of the WABA (proves the push path, not the field).
fn status_body() -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{ "id": WABA, "changes": [{ "field": "account_update", "value": {} }] }]
    })
    .to_string()
}

async fn marks(app: &ConnectionsApp) -> Vec<CoverageMarkRow> {
    app.db
        .table::<CoverageMarkRow>()
        .query(Query::partition(WABA))
        .await
        .unwrap()
        .items
}

async fn mark(app: &ConnectionsApp, writer: &str) -> Option<CoverageMarkRow> {
    marks(app).await.into_iter().find(|m| m.writer == writer)
}

/// Ann's Polling connection of WABA 1001, at `at`.
async fn polling(app: &ConnectionsApp, at: i64) -> String {
    app.clock.set(at);
    app.workspace_of(ANN).await;
    let res = app.connect(ANN, META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    res.body["connection"]["id"].as_str().unwrap().to_owned()
}

/// Ann's connection switched to Webhook mode (her app subscribed).
async fn webhook_mode(app: &ConnectionsApp, at: i64) -> String {
    let id = polling(app, at).await;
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

#[tokio::test]
async fn a_category_webhook_is_published_once_and_marks_the_watermark() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    app.clock.set(JAN_29 - HOUR);
    let body = impending_body(JAN_29 - 2 * HOUR);
    assert_eq!(app.post_webhook(&id, &body, META_APP_SECRET).await, 200);
    assert_eq!(app.post_webhook(&id, &body, META_APP_SECRET).await, 200);

    let updates = category_updates(&app);
    assert_eq!(updates.len(), 1, "Meta's retry is not a second fact");
    assert_eq!(updates[0].template.template_id, "3001");
    assert_eq!(updates[0].observed_at, JAN_29 - 2 * HOUR);
    assert!(matches!(
        &updates[0].reclassification,
        Reclassification::Impending { current_category, correct_category, applies_at }
            if current_category == "UTILITY"
                && correct_category == "MARKETING"
                && *applies_at == Some(JAN_29 - 2 * HOUR + DAY)
    ));

    let push = mark(&app, "push").await.expect("push mark");
    assert_eq!(push.kind, "template_category");
    assert_eq!(push.source, "webhook");
    assert_eq!(push.at, JAN_29 - HOUR, "covered until it arrived");
    assert_eq!(push.last_event_at, Some(JAN_29 - 2 * HOUR));
}

#[tokio::test]
async fn a_routine_poll_skips_a_covered_webhook_waba_but_the_safety_poll_runs() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    app.clock.set(JAN_29 - HOUR);
    app.post_webhook(&id, &impending_body(JAN_29 - 2 * HOUR), META_APP_SECRET)
        .await;
    let before = template_polls(&app);

    app.clock.set(JAN_29);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before, "covered: no Meta call");
    assert_eq!(mark(&app, "poll").await.map(|m| m.at), None);

    run(&app, SAFETY).await;
    assert_eq!(
        template_polls(&app),
        before + 1,
        "Safety Poll never skipped"
    );
    let poll = mark(&app, "poll").await.expect("poll mark");
    assert_eq!(poll.at, JAN_29);
    assert_eq!(poll.source, "polling");

    // The Safety Poll keeps the WABA covered for the next routine runs.
    app.clock.set(JAN_29 + 18 * HOUR);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before + 1);
}

#[tokio::test]
async fn a_missed_webhook_is_caught_by_the_safety_poll() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    // Webhooks cover the WABA (an earlier category event of another Template).
    app.clock.set(JAN_29 - 3 * HOUR);
    let earlier = impending_body(JAN_29 - 4 * HOUR).replace("3001", "3002");
    app.post_webhook(&id, &earlier, META_APP_SECRET).await;
    let published = states(&app).len();

    // Meta announces a Reclassification of 3001 but its webhook never comes.
    app.meta
        .update_template(WABA, "3001", json!({"correct_category": "MARKETING"}));
    app.clock.set(JAN_29);
    run(&app, ROUTINE).await;
    assert_eq!(states(&app).len(), published, "routine poll skipped");

    run(&app, SAFETY).await;
    let all = states(&app);
    assert_eq!(all.len(), published + 1);
    let caught = all.last().unwrap();
    assert_eq!(caught.template.template_id, "3001");
    assert_eq!(caught.correct_category.as_deref(), Some("MARKETING"));
    assert_eq!(caught.observed_at, JAN_29);
}

#[tokio::test]
async fn routine_polls_still_run_when_coverage_is_not_proven() {
    // Polling mode: always polled.
    let app = ConnectionsApp::new().await;
    polling(&app, JAN_29 - 2 * DAY).await;
    let before = template_polls(&app);
    app.clock.set(JAN_29);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before + 1);

    // Webhook mode, events arrive, but never a category update: the field
    // may not be subscribed in the user's app.
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    app.clock.set(JAN_29 - HOUR);
    assert_eq!(
        app.post_webhook(&id, &status_body(), META_APP_SECRET).await,
        200
    );
    let before = template_polls(&app);
    app.clock.set(JAN_29);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before + 1);
}

#[tokio::test]
async fn an_old_watermark_or_a_broken_push_path_does_not_cover() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    app.clock.set(JAN_29 - HOUR);
    app.post_webhook(&id, &impending_body(JAN_29 - 2 * HOUR), META_APP_SECRET)
        .await;
    let before = template_polls(&app);

    // Over a day without a push or a successful poll.
    app.clock.set(JAN_29 + 27 * HOUR);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before + 1);

    // Covered again by that poll, until webhooks fail (wrong App Secret).
    app.clock.advance(HOUR);
    assert_eq!(
        app.post_webhook(&id, &status_body(), "wrong-secret").await,
        401
    );
    app.clock.advance(HOUR);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before + 2);
}

fn tech_provider_category_body(time: i64) -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": WABA,
            "time": time,
            "changes": [{
                "field": "template_category_update",
                "value": {
                    "message_template_id": 3001,
                    "message_template_name": "order_update",
                    "message_template_language": "en_US",
                    "previous_category": "UTILITY",
                    "new_category": "MARKETING"
                }
            }]
        }]
    })
    .to_string()
}

#[tokio::test]
async fn tech_provider_webhooks_cover_like_webhook_mode() {
    let app = ConnectionsApp::new().await;
    app.clock.set(JAN_29 - 2 * DAY);
    app.workspace_of(ANN).await;
    app.set_flag(TECH_PROVIDER, None, Some(true)).await;
    let token = "EAAFakeBusinessTokenAnn0001abcd";
    app.meta.add_token(
        token,
        FakeToken::read_only(&[WABA])
            .with_messaging()
            .for_app(PRODUCT_APP_ID),
    );
    app.meta.add_signup_code("code-ann", PRODUCT_APP_ID, token);
    let res: Value = app
        .call(
            "POST",
            "/connections/tech-provider",
            Some(ANN),
            Some(json!({ "code": "code-ann", "waba_id": WABA })),
        )
        .await
        .body;
    assert_eq!(res["connection"]["data_mode"], "tech_provider", "{res}");

    app.clock.set(JAN_29 - HOUR);
    let body = tech_provider_category_body(JAN_29 - 2 * HOUR);
    assert_eq!(app.post_app_webhook(&body, PRODUCT_APP_SECRET).await, 200);
    let push = mark(&app, "push").await.expect("push mark");
    assert_eq!(push.source, "tech_provider");
    assert_eq!(category_updates(&app).len(), 1);

    let before = template_polls(&app);
    app.clock.set(JAN_29);
    run(&app, ROUTINE).await;
    assert_eq!(template_polls(&app), before);
    run(&app, SAFETY).await;
    assert_eq!(template_polls(&app), before + 1);
}

#[tokio::test]
async fn removing_the_connection_forgets_the_watermark() {
    let app = ConnectionsApp::new().await;
    let id = webhook_mode(&app, JAN_29 - 2 * DAY).await;
    app.clock.set(JAN_29 - HOUR);
    app.post_webhook(&id, &impending_body(JAN_29 - 2 * HOUR), META_APP_SECRET)
        .await;
    run(&app, SAFETY).await;
    assert_eq!(marks(&app).await.len(), 2);

    let res = app
        .call("DELETE", &format!("/connections/{id}"), Some(ANN), None)
        .await;
    assert!(res.status < 300, "{}", res.raw);
    assert!(marks(&app).await.is_empty());
}
