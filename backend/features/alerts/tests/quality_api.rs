//! Seam 1: `phone_quality.changed` in (SNS, as AWS delivers it) -> quality
//! Alert stored + email to the owner; the API shows it with its Playbook;
//! a recovery resolves it (`recovered`); flags `alerts` and
//! `quality_monitoring` gate it.

mod common;

use common::T0;
use common::seam1::*;
use infra_event_bus::Envelope;
use infra_notifier::Severity;
use shared_entities::flag_catalog::QUALITY_MONITORING;
use shared_entities::phone_quality::{self, PhoneQualityChanged, QualityChangeKind, QualityRating};

fn signal(
    ws: &str,
    kind: QualityChangeKind,
    from: QualityRating,
    to: QualityRating,
    revision: u32,
) -> PhoneQualityChanged {
    PhoneQualityChanged {
        workspace_id: ws.into(),
        waba_id: "1001".into(),
        phone_number_id: "2001".into(),
        display_phone_number: Some("+1 555-0100".into()),
        verified_name: Some("Acme".into()),
        kind,
        from_rating: Some(from),
        to_rating: to,
        detected_at: T0,
        revision,
        first_seen: false,
    }
}

fn quality_envelope(s: &PhoneQualityChanged) -> Envelope {
    Envelope::new(
        phone_quality::event_types::PHONE_QUALITY_CHANGED,
        phone_quality::VERSION,
        s.detected_at,
        s,
    )
    .unwrap()
    .with_id(s.event_id())
    .workspace(&s.workspace_id)
}

#[tokio::test]
async fn a_downgrade_opens_an_alert_emails_the_owner_and_a_recovery_resolves_it() {
    let app = app();
    let ws = app.sign_up().await;
    app.set_language("vi").await;
    let down = signal(
        &ws,
        QualityChangeKind::Downgrade,
        QualityRating::Green,
        QualityRating::Red,
        2,
    );
    app.deliver_sns(&quality_envelope(&down)).await;
    app.deliver_sns(&quality_envelope(&down)).await;

    let sent = app.notifier.sent();
    assert_eq!(sent.len(), 1, "redelivery dropped");
    let n = &sent[0].1;
    assert!(n.title.contains("+1 555-0100"), "{}", n.title);
    assert!(n.title.contains("Xếp hạng chất lượng giảm"), "{}", n.title);
    assert_eq!(n.severity, Severity::Critical);
    assert!(n.body.contains("WhatsApp Manager"), "{}", n.body);
    let urls: Vec<&str> = n.links.iter().map(|l| l.url.as_str()).collect();
    assert!(
        urls.contains(&format!("{APP_URL}/vi/settings/#phone-2001").as_str()),
        "{urls:?}"
    );

    let list = app
        .get("/alerts?type=quality_downgrade&locale=en", Some(OWNER))
        .await;
    assert_eq!(list.status, 200, "{}", list.body);
    let a = &list.body["alerts"][0];
    assert_eq!(a["type"], "quality_downgrade");
    assert_eq!(a["state"], "open");
    assert_eq!(a["severity"], "critical");
    assert_eq!(a["template"], serde_json::Value::Null);
    assert_eq!(a["phone_number"]["id"], "2001");
    assert_eq!(a["phone_number"]["display_phone_number"], "+1 555-0100");
    assert_eq!(a["from_quality"], "GREEN");
    assert_eq!(a["to_quality"], "RED");
    assert!(
        a["title"]
            .as_str()
            .unwrap()
            .contains("Quality Rating dropped"),
        "{a}"
    );
    let id = a["id"].as_str().unwrap().to_owned();

    let detail = app
        .get(&format!("/alerts/{id}?locale=en"), Some(OWNER))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    let playbook = &detail.body["playbook"];
    assert!(
        playbook["what"].as_str().unwrap().contains("low (RED)"),
        "{playbook}"
    );
    let links: Vec<&serde_json::Value> = playbook["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["link"].as_object().map(|_| &s["link"]))
        .collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["kind"], "phone_number");
    assert_eq!(links[0]["path"], "/settings/#phone-2001");

    // Back to GREEN: resolved by the product, no new email.
    let up = signal(
        &ws,
        QualityChangeKind::Recovery,
        QualityRating::Red,
        QualityRating::Green,
        3,
    );
    app.deliver_sns(&quality_envelope(&up)).await;
    assert_eq!(app.notifier.sent().len(), 1);
    let detail = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    let a = &detail.body["alert"];
    assert_eq!(a["state"], "resolved");
    assert_eq!(a["resolved"]["reason"], "recovered");
    assert_eq!(a["resolved"]["by"], serde_json::Value::Null);
    assert_eq!(a["resolved"]["recovered_to"], "GREEN");
}

#[tokio::test]
async fn quality_monitoring_off_means_no_alert() {
    let app = app();
    let ws = app.sign_up().await;
    app.set_flag(QUALITY_MONITORING, &ws, Some(false)).await;
    let down = signal(
        &ws,
        QualityChangeKind::Downgrade,
        QualityRating::Green,
        QualityRating::Yellow,
        2,
    );
    app.deliver_sns(&quality_envelope(&down)).await;
    assert!(app.notifier.sent().is_empty());
    let list = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 0);
}
