//! Seam 1 (ticket 32): `budget.threshold_reached` from `spend` -> a Budget
//! Alert stored, delivered to the owner in their language, readable with its
//! Budget facts and Playbook; a redelivery sends nothing twice.

mod common;

use common::seam1::*;
use infra_event_bus::Envelope;
use infra_notifier::Severity;
use serde_json::{Value, json};
use shared_entities::budget::{self, BudgetScope, BudgetThresholdLevel, BudgetThresholdReached};

fn signal(ws: &str, level: BudgetThresholdLevel, percent: i64) -> BudgetThresholdReached {
    BudgetThresholdReached {
        workspace_id: ws.into(),
        local_date: "2027-01-15".into(),
        scope: BudgetScope::Workspace,
        waba_id: None,
        threshold: level,
        threshold_percent: percent,
        budget_currency: "USD".into(),
        budget_micros: 100_000_000,
        spent_micros: 82_400_000,
        conversion_missing: false,
        detected_at: common::T0,
    }
}

fn envelope(s: &BudgetThresholdReached) -> Envelope {
    Envelope::new(
        budget::event_types::BUDGET_THRESHOLD_REACHED,
        budget::VERSION,
        s.detected_at,
        s,
    )
    .unwrap()
    .with_id(s.event_id())
    .workspace(&s.workspace_id)
}

#[tokio::test]
async fn a_budget_threshold_signal_opens_an_alert_and_emails_the_owner() {
    let app = app();
    let ws = app.sign_up().await;
    app.set_language("vi").await;

    let warning = signal(&ws, BudgetThresholdLevel::Warning, 80);
    app.deliver_sns(&envelope(&warning)).await;
    // Redelivery of the same signal is dropped.
    app.deliver_sns(&envelope(&warning)).await;

    let sent = app.notifier.sent();
    assert_eq!(sent.len(), 1);
    let n = &sent[0].1;
    assert!(n.title.contains("Ngân sách hằng ngày"), "{}", n.title);
    assert_eq!(n.severity, Severity::Warning);
    assert!(n.body.contains("100 USD"), "{}", n.body);
    assert!(n.body.contains("82.4 USD"), "{}", n.body);

    let list = app
        .get("/alerts?type=budget_warning&locale=en", Some(OWNER))
        .await;
    assert_eq!(list.status, 200, "{}", list.body);
    let alerts = list.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    let a = &alerts[0];
    let id = a["id"].as_str().unwrap().to_owned();
    assert_eq!(a["type"], "budget_warning");
    assert_eq!(a["state"], "open");
    assert_eq!(a["severity"], "warning");
    assert_eq!(a["template"], Value::Null);
    assert_eq!(a["phone_number"], Value::Null);
    assert_eq!(
        a["budget"],
        json!({
            "scope": "workspace",
            "waba_id": null,
            "local_date": "2027-01-15",
            "threshold_percent": 80,
            "budget_micros": 100_000_000,
            "spent_micros": 82_400_000,
            "currency": "USD",
            "conversion_missing": false,
        })
    );
    assert!(
        a["title"]
            .as_str()
            .unwrap()
            .contains("Daily Budget nearly reached"),
        "{a}"
    );

    let detail = app
        .get(&format!("/alerts/{id}?locale=en"), Some(OWNER))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    let playbook = &detail.body["playbook"];
    assert!(playbook["what"].as_str().unwrap().contains("80%"));
    assert!(playbook["what"].as_str().unwrap().contains("100 USD"));
    let steps = playbook["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["link"]["kind"], "spend");
    assert_eq!(steps[0]["link"]["path"], "/spend/");
    assert_eq!(steps[1]["link"]["kind"], "budget");
    assert_eq!(steps[1]["link"]["path"], "/settings/#budgets");
    let urls: Vec<&str> = n.links.iter().map(|l| l.url.as_str()).collect();
    assert!(
        urls.contains(&format!("{APP_URL}/vi/settings/#budgets").as_str()),
        "{urls:?}"
    );
    assert!(
        urls.contains(&format!("{APP_URL}/vi/spend/").as_str()),
        "{urls:?}"
    );

    // The exceeded threshold is its own Alert (critical), same day. A later
    // second, so it sorts first: Alert ids of one second sort by hash.
    app.clock.advance(1);
    let exceeded = signal(&ws, BudgetThresholdLevel::Exceeded, 100);
    app.deliver_sns(&envelope(&exceeded)).await;
    let sent = app.notifier.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1.severity, Severity::Critical);
    let all = app.get("/alerts?locale=en", Some(OWNER)).await;
    assert_eq!(all.body["alerts"].as_array().unwrap().len(), 2);
    assert_eq!(all.body["alerts"][0]["type"], "budget_exceeded");
    assert_eq!(all.body["alerts"][0]["severity"], "critical");
}

#[tokio::test]
async fn a_waba_budget_alert_shows_its_scope_and_missing_conversion_context() {
    let app = app();
    let ws = app.sign_up().await;
    let mut s = signal(&ws, BudgetThresholdLevel::Exceeded, 100);
    s.scope = BudgetScope::Waba;
    s.waba_id = Some("1001".into());
    s.spent_micros = 110_000_000;
    s.conversion_missing = true;
    app.deliver_sns(&envelope(&s)).await;

    let list = app
        .get("/alerts?type=budget_exceeded&locale=en", Some(OWNER))
        .await;
    let a = &list.body["alerts"][0];
    assert_eq!(a["budget"]["scope"], "waba");
    assert_eq!(a["budget"]["waba_id"], "1001");
    assert_eq!(a["budget"]["conversion_missing"], true);
    let id = a["id"].as_str().unwrap();
    let detail = app
        .get(&format!("/alerts/{id}?locale=en"), Some(OWNER))
        .await;
    assert!(
        detail.body["playbook"]["what"]
            .as_str()
            .unwrap()
            .contains("WABA 1001"),
        "{}",
        detail.body
    );
    assert!(
        detail.body["playbook"]["what"]
            .as_str()
            .unwrap()
            .contains("original currency"),
        "{}",
        detail.body
    );
}
