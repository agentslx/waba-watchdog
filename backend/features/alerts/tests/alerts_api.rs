//! Seam 1: signal in (SNS event, as AWS delivers it) -> Alert stored +
//! email sent via the fake notifier; the Alerts API (list, detail with
//! Playbook, acknowledge, resolve); outbox retries on the schedule; auth
//! and the `alerts` flag.

mod common;

use common::seam1::*;
use common::{T0, applied, impending};
use infra_notifier::{DeliveryError, Destination, Severity};
use shared_entities::reclassification::ReclassificationDetected;

async fn setup() -> (TestApp, String) {
    let app = app();
    let ws = app.sign_up().await;
    (app, ws)
}

fn for_ws(mut s: ReclassificationDetected, ws: &str) -> ReclassificationDetected {
    s.workspace_id = ws.to_owned();
    s
}

#[tokio::test]
async fn a_reclassification_signal_opens_an_alert_and_emails_the_owner_in_their_language() {
    let (app, ws) = setup().await;
    app.set_language("vi").await;
    let s = for_ws(impending(3), &ws);
    app.deliver_sns(&envelope(&s)).await;

    let sent = app.notifier.sent();
    assert_eq!(sent.len(), 1);
    let (to, n) = &sent[0];
    assert_eq!(
        to,
        &Destination::Email {
            to: OWNER_EMAIL.into()
        }
    );
    assert!(n.title.contains("order_update"), "{}", n.title);
    assert!(n.title.contains("Sắp bị phân loại lại"), "{}", n.title);
    assert_eq!(n.severity, Severity::Warning);
    assert!(n.body.contains("Marketing"));
    let urls: Vec<&str> = n.links.iter().map(|l| l.url.as_str()).collect();
    let list = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(list.status, 200, "{}", list.body);
    let alerts = list.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    let id = alerts[0]["id"].as_str().unwrap();
    assert_eq!(
        urls,
        vec![
            format!("{APP_URL}/vi/alerts/view/?id={id}").as_str(),
            format!("{APP_URL}/vi/templates/lint/?template=3001").as_str(),
            format!("{APP_URL}/vi/templates/view/?id=3001").as_str(),
        ]
    );
    assert_eq!(alerts[0]["type"], "reclassification_impending");
    assert_eq!(alerts[0]["state"], "open");
    assert_eq!(alerts[0]["severity"], "warning");
    assert_eq!(alerts[0]["template"]["id"], "3001");
    assert_eq!(alerts[0]["to_category"], "MARKETING");
    // English by default in the app (the app sends its locale).
    assert!(
        alerts[0]["title"]
            .as_str()
            .unwrap()
            .starts_with("Reclassification coming")
    );

    let detail = app
        .get(&format!("/alerts/{id}?locale=pt-BR"), Some(OWNER))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    assert!(
        detail.body["alert"]["title"]
            .as_str()
            .unwrap()
            .starts_with("Reclassificação prevista")
    );
    let playbook = &detail.body["playbook"];
    assert!(playbook["what"].as_str().unwrap().contains("Marketing"));
    let steps = playbook["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0]["link"]["kind"], "lint");
    assert_eq!(steps[0]["link"]["path"], "/templates/lint/?template=3001");
    assert_eq!(steps[2]["link"]["path"], "/templates/view/?id=3001");
    let deliveries = detail.body["deliveries"].as_array().unwrap();
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0]["channel"], "email");
    assert_eq!(deliveries[0]["status"], "delivered");
    assert_eq!(deliveries[0]["attempts"], 1);
}

#[tokio::test]
async fn a_redelivered_signal_sends_nothing_twice() {
    let (app, ws) = setup().await;
    let e = envelope(&for_ws(impending(3), &ws));
    app.deliver_sns(&e).await;
    app.deliver_sns(&e).await;
    assert_eq!(app.notifier.sent().len(), 1);
    let list = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_failed_email_is_retried_by_the_schedule() {
    let (app, ws) = setup().await;
    app.notifier
        .fail_next(DeliveryError::retryable("ses throttled"));
    app.deliver_sns(&envelope(&for_ws(applied(4), &ws))).await;
    assert!(app.notifier.sent().is_empty());
    let list = app.get("/alerts", Some(OWNER)).await;
    let id = list.body["alerts"][0]["id"].as_str().unwrap().to_owned();
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    assert_eq!(d.body["deliveries"][0]["status"], "pending");
    assert_eq!(d.body["deliveries"][0]["next_attempt_at"], T0 + 60);

    // Too early: nothing.
    app.clock.advance(30);
    app.run_schedule().await;
    assert!(app.notifier.sent().is_empty());
    app.clock.advance(30);
    app.run_schedule().await;
    assert_eq!(app.notifier.sent().len(), 1);
    assert_eq!(app.notifier.sent()[0].1.severity, Severity::Critical);
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    assert_eq!(d.body["deliveries"][0]["status"], "delivered");
    assert_eq!(d.body["deliveries"][0]["attempts"], 2);
    // Applied: the appeal deadline is shown.
    assert_eq!(d.body["alert"]["appeal_until"], T0 + 60 * 86_400);
}

#[tokio::test]
async fn a_permanent_failure_shows_on_the_alert_and_in_health() {
    let (app, ws) = setup().await;
    app.notifier
        .fail_next(DeliveryError::permanent("address rejected"));
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    let list = app.get("/alerts", Some(OWNER)).await;
    let id = list.body["alerts"][0]["id"].as_str().unwrap().to_owned();
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    assert_eq!(d.body["deliveries"][0]["status"], "failed");
    let health =
        infra_health::HealthCounters::new(app.db.clone(), std::sync::Arc::new(app.clock.clone()));
    let days = health.days(1).await.unwrap();
    assert_eq!(days[0].count(infra_health::counters::DELIVERY_FAILED), 1);
}

#[tokio::test]
async fn members_acknowledge_and_resolve_alerts() {
    let (app, ws) = setup().await;
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    let id = app.get("/alerts", Some(OWNER)).await.body["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    app.clock.advance(60);
    let ack = app
        .post(&format!("/alerts/{id}/acknowledge"), Some(OWNER))
        .await;
    assert_eq!(ack.status, 200, "{}", ack.body);
    assert_eq!(ack.body["alert"]["state"], "acknowledged");
    assert_eq!(ack.body["alert"]["acknowledged"]["by"], OWNER_EMAIL);
    assert_eq!(ack.body["alert"]["acknowledged"]["at"], T0 + 60);
    // Again: no change.
    let again = app
        .post(&format!("/alerts/{id}/acknowledge"), Some(OWNER))
        .await;
    assert_eq!(again.body["alert"]["acknowledged"]["at"], T0 + 60);

    let open = app.get("/alerts?state=open", Some(OWNER)).await;
    assert!(open.body["alerts"].as_array().unwrap().is_empty());
    let acked = app.get("/alerts?state=acknowledged", Some(OWNER)).await;
    assert_eq!(acked.body["alerts"].as_array().unwrap().len(), 1);

    let resolved = app
        .post(&format!("/alerts/{id}/resolve"), Some(OWNER))
        .await;
    assert_eq!(resolved.body["alert"]["state"], "resolved");
    assert_eq!(resolved.body["alert"]["resolved"]["by"], OWNER_EMAIL);
    assert_eq!(resolved.body["alert"]["resolved"]["reason"], "by_user");
    let conflict = app
        .post(&format!("/alerts/{id}/acknowledge"), Some(OWNER))
        .await;
    assert_eq!(conflict.status, 409);
    assert_eq!(conflict.body["code"], "alert_resolved");

    // History keeps it; a new signal opens a new Alert.
    app.deliver_sns(&envelope(&for_ws(impending(5), &ws))).await;
    let all = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(all.body["alerts"].as_array().unwrap().len(), 2);
    let by_type = app
        .get("/alerts?type=reclassification_applied", Some(OWNER))
        .await;
    assert!(by_type.body["alerts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn an_applied_reclassification_resolves_the_impending_alert() {
    let (app, ws) = setup().await;
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    app.clock.advance(86_400);
    app.deliver_sns(&envelope(&for_ws(applied(4), &ws))).await;
    let all = app.get("/alerts", Some(OWNER)).await;
    let alerts = all.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0]["type"], "reclassification_applied");
    assert_eq!(alerts[0]["state"], "open");
    assert_eq!(alerts[1]["state"], "resolved");
    assert_eq!(alerts[1]["resolved"]["reason"], "superseded");
    assert_eq!(alerts[1]["resolved"]["by"], serde_json::Value::Null);
    assert_eq!(app.notifier.sent().len(), 2);
}

#[tokio::test]
async fn routes_need_auth_a_workspace_and_the_flag() {
    let (app, ws) = setup().await;
    assert_eq!(app.get("/alerts", None).await.status, 401);
    let res = app.get("/alerts", Some(STRANGER)).await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "workspace_not_found");
    assert_eq!(app.get("/alerts?state=nope", Some(OWNER)).await.status, 400);
    assert_eq!(app.get("/alerts?cursor=zz", Some(OWNER)).await.status, 400);
    let missing = app.get("/alerts/00000000001234abcd", Some(OWNER)).await;
    assert_eq!(missing.status, 404);
    assert_eq!(missing.body["code"], "alert_not_found");
    assert_eq!(app.get("/alerts/..%2Fx", Some(OWNER)).await.status, 404);

    app.set_flag(shared_entities::flag_catalog::ALERTS, &ws, Some(false))
        .await;
    let off = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(off.status, 403);
    assert_eq!(off.body["code"], "feature_disabled");
    // Signals are ignored while off.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    assert!(app.notifier.sent().is_empty());
    app.set_flag(shared_entities::flag_catalog::ALERTS, &ws, None)
        .await;
    let on = app.get("/alerts", Some(OWNER)).await;
    assert!(on.body["alerts"].as_array().unwrap().is_empty());
}
