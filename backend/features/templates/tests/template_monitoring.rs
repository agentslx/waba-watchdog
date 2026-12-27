//! Seam 1: Template monitoring. `ingest`'s `observation.template_state`
//! readings (SNS) become Template state, revisions with snapshots and
//! `reclassification.detected` signals; the app reads the flagged view and
//! the Template detail with history. Product flag catalog
//! (`template_monitoring` on by default).

mod common;

use common::{CUSTOMER, STRANGER, T0, TestApp, app_with_flags, product_flags};
use infra_db::Query;
use infra_event_bus::Envelope;
use serde_json::json;
use shared_entities::flag_catalog::TEMPLATE_MONITORING;
use shared_entities::observation::{self, TemplateRef, TemplateState};
use shared_entities::reclassification::{
    ReclassificationDetected, ReclassificationKind, event_types,
};
use templates::data::datasources::template_state_datasource::TemplateObservationRow;

const DAY: i64 = 86_400;
const WABA: &str = "1001";
const ORDER: &str = "3001";
const SALE: &str = "3002";

fn state(template_id: &str, category: &str, correct: Option<&str>, at: i64) -> TemplateState {
    let body = if template_id == ORDER {
        "Order {{1}} shipped"
    } else {
        "Spring sale: 20% off"
    };
    let components = json!([{"type": "BODY", "text": body}]).to_string();
    TemplateState {
        template: TemplateRef {
            waba_id: WABA.into(),
            template_id: template_id.into(),
            name: Some(
                if template_id == ORDER {
                    "order_update"
                } else {
                    "spring_sale"
                }
                .into(),
            ),
            language: Some("en_US".into()),
        },
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: correct.map(Into::into),
        previous_category: None,
        content_sha256: format!("sha-{body}"),
        components: Some(components),
        observed_at: at,
    }
}

fn envelope(ws: &str, s: &TemplateState) -> Envelope {
    Envelope::new(
        observation::event_types::TEMPLATE_STATE,
        observation::VERSION,
        s.observed_at,
        s,
    )
    .unwrap()
    .with_id(format!("obs-{}-{}", s.template.template_id, s.observed_at))
    .workspace(ws)
    .connection("conn-1")
}

async fn setup() -> (TestApp, String) {
    let app = app_with_flags(None, true, product_flags());
    let ws = app.sign_up().await;
    (app, ws)
}

fn signals(app: &TestApp) -> Vec<(String, ReclassificationDetected)> {
    app.bus
        .published_of(event_types::RECLASSIFICATION_DETECTED)
        .into_iter()
        .map(|e| (e.id.clone(), e.decode().unwrap()))
        .collect()
}

#[tokio::test]
async fn readings_become_state_and_history_and_signals() {
    let (app, ws) = setup().await;
    app.deliver(envelope(&ws, &state(ORDER, "UTILITY", None, T0)))
        .await
        .unwrap();
    app.deliver(envelope(&ws, &state(SALE, "MARKETING", None, T0)))
        .await
        .unwrap();
    assert!(signals(&app).is_empty(), "nothing flagged on first sight");

    let all = app.get("/templates/catalog", Some(CUSTOMER)).await;
    assert_eq!(all.status, 200, "{}", all.body);
    assert_eq!(all.body["templates"].as_array().unwrap().len(), 2);
    assert_eq!(
        all.body["templates"][0]["id"], ORDER,
        "Meta ids stay strings"
    );
    assert_eq!(all.body["next"], json!(null));
    let flagged = app
        .get("/templates/catalog?flagged=true", Some(CUSTOMER))
        .await;
    assert_eq!(flagged.body["templates"], json!([]));

    // Meta announces the change: Impending, once.
    let impending = state(ORDER, "UTILITY", Some("MARKETING"), T0 + DAY);
    app.deliver(envelope(&ws, &impending)).await.unwrap();
    app.deliver(envelope(&ws, &impending)).await.unwrap();
    let s = signals(&app);
    assert_eq!(s.len(), 1);
    let (id, signal) = &s[0];
    assert_eq!(signal.kind, ReclassificationKind::Impending);
    assert_eq!(signal.workspace_id, ws);
    assert_eq!(signal.template_id, ORDER);
    assert_eq!(signal.template_name, "order_update");
    assert_eq!(signal.from_category.as_deref(), Some("UTILITY"));
    assert_eq!(signal.to_category, "MARKETING");
    assert_eq!(signal.detected_at, T0 + DAY);
    assert!(!signal.first_seen);
    assert_eq!(*id, signal.event_id());

    let flagged = app
        .get("/templates/catalog?flagged=true", Some(CUSTOMER))
        .await;
    let list = flagged.body["templates"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["flag"], "impending");
    assert_eq!(list[0]["category"], "UTILITY");
    assert_eq!(list[0]["correct_category"], "MARKETING");
    assert_eq!(list[0]["impending_since"], T0 + DAY);

    // Applied, and Meta omits the previous Category: diff with stored state.
    let applied = state(ORDER, "MARKETING", None, T0 + 3 * DAY);
    app.deliver(envelope(&ws, &applied)).await.unwrap();
    let s = signals(&app);
    assert_eq!(s.len(), 2);
    assert_eq!(s[1].1.kind, ReclassificationKind::Applied);
    assert_eq!(s[1].1.from_category.as_deref(), Some("UTILITY"));
    assert_eq!(s[1].1.to_category, "MARKETING");
    assert_ne!(s[0].0, s[1].0);

    let detail = app
        .get(&format!("/templates/catalog/{ORDER}"), Some(CUSTOMER))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    let t = &detail.body["template"];
    assert_eq!(t["flag"], "applied");
    assert_eq!(t["category"], "MARKETING");
    assert_eq!(t["applied"]["from"], "UTILITY");
    assert_eq!(t["applied"]["at"], T0 + 3 * DAY);
    assert_eq!(t["applied"]["appeal_until"], T0 + 63 * DAY);
    assert_eq!(detail.body["components"][0]["text"], "Order {{1}} shipped");
    let history = detail.body["history"].as_array().unwrap();
    assert_eq!(history.len(), 3, "newest first");
    assert_eq!(history[0]["changes"], json!(["category_applied"]));
    assert_eq!(history[0]["previous_category"], "UTILITY");
    assert_eq!(history[1]["changes"], json!(["impending"]));
    assert_eq!(history[2]["changes"], json!(["first_seen"]));
    assert_eq!(history[2]["components"][0]["text"], "Order {{1}} shipped");
}

#[tokio::test]
async fn category_state_observation_first_writer_wins() {
    let (app, ws) = setup().await;
    app.deliver(envelope(
        &ws,
        &state(ORDER, "UTILITY", Some("MARKETING"), T0),
    ))
    .await
    .unwrap();
    app.deliver(envelope(
        &ws,
        &state(ORDER, "UTILITY", Some("MARKETING"), T0 + DAY),
    ))
    .await
    .unwrap();
    let rows = app
        .db
        .table::<TemplateObservationRow>()
        .query(Query::partition(&ws))
        .await
        .unwrap()
        .items;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].template_id, ORDER);
    assert_eq!(rows[0].category.as_deref(), Some("UTILITY"));
    assert_eq!(rows[0].correct_category.as_deref(), Some("MARKETING"));
    assert_eq!(rows[0].observed_at, T0, "the first reading wins");
}

#[tokio::test]
async fn a_failed_publish_stores_nothing_and_the_redelivery_signals_once() {
    let (app, ws) = setup().await;
    app.deliver(envelope(&ws, &state(ORDER, "UTILITY", None, T0)))
        .await
        .unwrap();
    let e = envelope(&ws, &state(ORDER, "UTILITY", Some("MARKETING"), T0 + DAY));
    app.bus.fail_next(1);
    assert!(app.deliver(e.clone()).await.is_err(), "SNS retries");
    let detail = app
        .get(&format!("/templates/catalog/{ORDER}"), Some(CUSTOMER))
        .await;
    assert_eq!(detail.body["template"]["flag"], json!(null));

    app.deliver(e).await.unwrap();
    assert_eq!(signals(&app).len(), 1);
    let detail = app
        .get(&format!("/templates/catalog/{ORDER}"), Some(CUSTOMER))
        .await;
    assert_eq!(detail.body["template"]["flag"], "impending");
}

#[tokio::test]
async fn an_older_reading_does_not_undo_a_newer_one() {
    let (app, ws) = setup().await;
    app.deliver(envelope(&ws, &state(ORDER, "MARKETING", None, T0 + DAY)))
        .await
        .unwrap();
    app.deliver(envelope(&ws, &state(ORDER, "UTILITY", None, T0)))
        .await
        .unwrap();
    let detail = app
        .get(&format!("/templates/catalog/{ORDER}"), Some(CUSTOMER))
        .await;
    assert_eq!(detail.body["template"]["category"], "MARKETING");
    assert!(signals(&app).is_empty());
}

#[tokio::test]
async fn templates_stay_in_their_workspace() {
    let (app, ws) = setup().await;
    app.deliver(envelope(&ws, &state(ORDER, "UTILITY", None, T0)))
        .await
        .unwrap();
    app.deliver(envelope("ws-other", &state(SALE, "MARKETING", None, T0)))
        .await
        .unwrap();
    let all = app.get("/templates/catalog", Some(CUSTOMER)).await;
    assert_eq!(all.body["templates"].as_array().unwrap().len(), 1);
    let other = app
        .get(&format!("/templates/catalog/{SALE}"), Some(CUSTOMER))
        .await;
    assert_eq!(other.status, 404);
    assert_eq!(other.body["code"], "template_not_found");
    let bad = app
        .get("/templates/catalog/not-an-id", Some(CUSTOMER))
        .await;
    assert_eq!(bad.status, 404);
}

#[tokio::test]
async fn routes_need_auth_a_workspace_and_the_flag() {
    let (app, ws) = setup().await;
    assert_eq!(app.get("/templates/catalog", None).await.status, 401);
    let res = app.get("/templates/catalog", Some(STRANGER)).await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (404, Some("workspace_not_found"))
    );
    assert_eq!(
        app.get("/templates/catalog?flagged=maybe", Some(CUSTOMER))
            .await
            .status,
        400
    );

    app.set_flag(TEMPLATE_MONITORING, Some(&ws), Some(false))
        .await;
    for path in ["/templates/catalog", "/templates/catalog/3001"] {
        let res = app.get(path, Some(CUSTOMER)).await;
        assert_eq!(res.status, 403, "{path}");
        assert_eq!(res.body["code"], "feature_disabled");
    }
    // Readings are ignored while off: nothing stored, nothing signalled.
    app.deliver(envelope(
        &ws,
        &state(ORDER, "UTILITY", Some("MARKETING"), T0),
    ))
    .await
    .unwrap();
    assert!(signals(&app).is_empty());
    app.set_flag(TEMPLATE_MONITORING, Some(&ws), None).await;
    let all = app.get("/templates/catalog", Some(CUSTOMER)).await;
    assert_eq!(all.body["templates"], json!([]));
}
