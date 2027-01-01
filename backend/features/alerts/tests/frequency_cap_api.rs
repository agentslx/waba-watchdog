//! Seam 1 (ticket 33): `frequency_cap.counted` in (SNS) -> a
//! Frequency-Cap spike Alert when a WABA's window count reaches the
//! Workspace threshold; one email; 1-hour cooldown per WABA; settings
//! overrides.

mod common;

use std::sync::Arc;

use common::T0;
use common::seam1::*;
use infra_event_bus::{Envelope, Filter, MemoryBus};
use shared_entities::frequency_cap::{self, FrequencyCapCounted};
use shared_entities::observation::{
    self, FREQUENCY_CAP_ERROR_CODE, MessageError, MessageStatus, MessageStatusKind,
};

fn event(
    ws: &str,
    waba: &str,
    count: i64,
    window_start: i64,
    occurred_at: i64,
    suffix: &str,
) -> Envelope {
    let s = FrequencyCapCounted {
        workspace_id: ws.into(),
        waba_id: waba.into(),
        occurred_at,
        window_start,
        window_minutes: 15,
        count,
    };
    Envelope::new(
        frequency_cap::event_types::FREQUENCY_CAP_COUNTED,
        frequency_cap::VERSION,
        occurred_at,
        &s,
    )
    .unwrap()
    .with_id(frequency_cap::failed_event_id(
        ws,
        waba,
        &format!("{window_start}-{suffix}"),
    ))
    .workspace(ws)
}

async fn spike(app: &TestApp, ws: &str, waba: &str, window_start: i64, first: i64) {
    for i in 0..20 {
        app.deliver_sns(&event(
            ws,
            waba,
            first + i,
            window_start,
            window_start + i,
            &format!("f{i}"),
        ))
        .await;
    }
}

#[tokio::test]
async fn twenty_failures_in_a_window_open_one_alert_with_playbook_and_email() {
    let app = app();
    let ws = app.sign_up().await;
    app.set_language("vi").await;

    for i in 1..20 {
        app.deliver_sns(&event(&ws, "1001", i, T0, T0 + i, "same-window"))
            .await;
    }
    assert!(app.notifier.sent().is_empty(), "below threshold");
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.status, 200, "{}", list.body);
    assert!(list.body["alerts"].as_array().unwrap().is_empty());

    let last = event(&ws, "1001", 20, T0, T0 + 20, "same-window");
    app.deliver_sns(&last).await;
    // Redelivery of the same count: no duplicate Alert or email.
    app.deliver_sns(&last).await;
    assert_eq!(app.notifier.sent().len(), 1);

    let sent = app.notifier.sent();
    let n = &sent[0].1;
    assert!(n.title.contains("WABA 1001"), "{}", n.title);
    assert!(n.title.contains("giới hạn tần suất"), "{}", n.title);
    assert!(n.body.contains("20"), "{}", n.body);
    assert!(n.body.contains("15"), "{}", n.body);
    let urls: Vec<&str> = n.links.iter().map(|l| l.url.as_str()).collect();
    assert!(
        urls.iter().any(|u| u.contains("/vi/alerts/view/?id=")),
        "{urls:?}"
    );

    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    let alerts = list.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    let a = &alerts[0];
    assert_eq!(a["type"], "frequency_cap");
    assert_eq!(a["state"], "open");
    assert_eq!(a["severity"], "warning");
    assert_eq!(a["template"], serde_json::Value::Null);
    assert_eq!(a["phone_number"], serde_json::Value::Null);
    let id = a["id"].as_str().unwrap().to_owned();

    let detail = app
        .get(&format!("/alerts/{id}?locale=en"), Some(OWNER))
        .await;
    assert_eq!(detail.status, 200, "{}", detail.body);
    assert!(
        detail.body["alert"]["title"]
            .as_str()
            .unwrap()
            .contains("Frequency-Cap Failures spiked")
    );
    let playbook = &detail.body["playbook"];
    assert!(
        playbook["what"].as_str().unwrap().contains("Frequency-Cap"),
        "{playbook}"
    );
    assert!(
        playbook["why"].as_str().unwrap().contains("Marketing"),
        "{playbook}"
    );
    let steps = playbook["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert!(steps[0]["text"].as_str().unwrap().contains("Pause"));
    assert!(
        steps[1]["text"]
            .as_str()
            .unwrap()
            .contains("window to reset")
    );
}

#[tokio::test]
async fn cooldown_suppresses_a_second_spike_within_an_hour_then_a_new_spike_fires() {
    let app = app();
    let ws = app.sign_up().await;
    spike(&app, &ws, "1001", T0, 1).await;
    assert_eq!(app.notifier.sent().len(), 1);
    let status = app
        .get("/alerts?type=frequency_cap", Some(OWNER))
        .await
        .body["alerts"][0]
        .clone();
    let first_id = status["id"].as_str().unwrap().to_owned();

    // 10 minutes later: another spike window reaches the threshold, but the
    // WABA is inside its 1-hour cooldown.
    app.clock.advance(600);
    app.deliver_sns(&event(&ws, "1001", 20, T0 + 900, T0 + 600, "second"))
        .await;
    assert_eq!(app.notifier.sent().len(), 1);
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 1);

    // After the hour: a new spike fires a new Alert (spike Alerts do not
    // resolve by themselves).
    app.clock.advance(3_001);
    app.deliver_sns(&event(&ws, "1001", 20, T0 + 3_600, T0 + 3_601, "third"))
        .await;
    assert_eq!(app.notifier.sent().len(), 2);
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    let alerts = list.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 2);
    let ids: Vec<&str> = alerts.iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&first_id.as_str()));
    // The first Alert is still open: only a Member resolves spike Alerts.
    let old = app.get(&format!("/alerts/{first_id}"), Some(OWNER)).await;
    assert_eq!(old.body["alert"]["state"], "open");
    assert_eq!(old.body["alert"]["resolved"], serde_json::Value::Null);
}

#[tokio::test]
async fn ten_failures_in_each_of_two_windows_do_not_add_up() {
    let app = app();
    let ws = app.sign_up().await;
    // Fixed-window semantics (not a rolling total): each 15-minute window
    // counts on its own. 10 failures in window N (counts 1..=10) plus 10 in
    // window N+1 (counts 1..=10) are 20 in total, but neither window reaches
    // the default threshold of 20, so no Alert fires.
    for i in 1..=10 {
        app.deliver_sns(&event(&ws, "1001", i, T0, T0 + i, &format!("n{i}")))
            .await;
    }
    for i in 1..=10 {
        app.deliver_sns(&event(
            &ws,
            "1001",
            i,
            T0 + 900,
            T0 + 900 + i,
            &format!("m{i}"),
        ))
        .await;
    }
    assert!(
        app.notifier.sent().is_empty(),
        "two half-full windows must not add up"
    );
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn resolving_by_hand_does_not_bypass_the_cooldown() {
    let app = app();
    let ws = app.sign_up().await;
    spike(&app, &ws, "1001", T0, 1).await;
    assert_eq!(app.notifier.sent().len(), 1);
    let id = app
        .get("/alerts?type=frequency_cap", Some(OWNER))
        .await
        .body["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // A Member resolves the first spike by hand.
    let resolved = app
        .post(&format!("/alerts/{id}/resolve"), Some(OWNER))
        .await;
    assert_eq!(resolved.body["alert"]["state"], "resolved");

    // A new spike 10 minutes later is still suppressed: the cooldown is per
    // WABA and time based, so resolving the old Alert by hand does not end
    // it.
    app.clock.advance(600);
    app.deliver_sns(&event(&ws, "1001", 20, T0 + 900, T0 + 600, "after-resolve"))
        .await;
    assert_eq!(app.notifier.sent().len(), 1);
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn wabas_are_isolated_for_counters_and_cooldown() {
    let app = app();
    let ws = app.sign_up().await;
    spike(&app, &ws, "1001", T0, 1).await;
    app.deliver_sns(&event(&ws, "1002", 20, T0, T0, "other-waba"))
        .await;
    assert_eq!(app.notifier.sent().len(), 2);
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn threshold_and_cooldown_come_from_the_effective_settings() {
    let app = app();
    let ws = app.sign_up().await;

    // Admin default: 2 failures (in a workspace with no override yet).
    let res = app
        .send_json(
            "PUT",
            "/alerts/admin/thresholds/frequency_cap_failures",
            Some(ADMIN),
            serde_json::json!({"value": 2, "reason": "low test threshold"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    app.deliver_sns(&event(&ws, "1001", 2, T0, T0, "admin-default"))
        .await;
    assert_eq!(app.notifier.sent().len(), 1);

    // Workspace override: 4 failures and a 1-minute cooldown.
    for (key, value) in [
        ("frequency_cap_failures", serde_json::json!(4)),
        ("frequency_cap_cooldown_minutes", serde_json::json!(1)),
    ] {
        let res = app
            .send_json(
                "PUT",
                &format!("/alerts/settings/thresholds/{key}"),
                Some(OWNER),
                serde_json::json!({"value": value}),
            )
            .await;
        assert_eq!(res.status, 200, "{}", res.body);
    }
    // New WABA avoids the first cooldown.
    app.deliver_sns(&event(&ws, "1002", 3, T0, T0, "below-override"))
        .await;
    assert_eq!(app.notifier.sent().len(), 1);
    app.deliver_sns(&event(&ws, "1002", 4, T0, T0, "at-override"))
        .await;
    assert_eq!(app.notifier.sent().len(), 2);

    // 1-minute cooldown: still suppressed at 30 s, fires at 61 s.
    app.clock.advance(30);
    app.deliver_sns(&event(&ws, "1002", 4, T0 + 3600, T0 + 3600, "cool"))
        .await;
    assert_eq!(app.notifier.sent().len(), 2);
    app.clock.advance(31);
    app.deliver_sns(&event(&ws, "1002", 4, T0 + 7200, T0 + 7200, "after"))
        .await;
    assert_eq!(app.notifier.sent().len(), 3);
}

#[tokio::test]
async fn alerts_flag_off_means_no_frequency_cap_alert() {
    let app = app();
    let ws = app.sign_up().await;
    app.set_flag("alerts", &ws, Some(false)).await;
    spike(&app, &ws, "1001", T0, 1).await;
    assert!(app.notifier.sent().is_empty());
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    assert_eq!(list.status, 403);
}

#[tokio::test]
async fn a_failed_status_with_131049_flows_from_spend_into_an_alert_at_twenty() {
    let app = app();
    let ws = app.sign_up().await;
    let bus = Arc::new(MemoryBus::new());
    bus.subscribe(
        Filter::event_types([frequency_cap::event_types::FREQUENCY_CAP_COUNTED]),
        alerts::events(&app.infra),
    );
    let spend_infra = spend::Infra {
        db: app.db.clone(),
        verifier: app.infra.verifier.clone(),
        clock: app.infra.clock.clone(),
        book_cache: Default::default(),
        fx_rates: Arc::new(infra_fx::FakeFx::new()),
        cipher: Arc::new(infra_cipher::Keyring::parse(KEYRING).unwrap()),
        graph: infra_meta_graph::GraphClient::new(
            infra_http::client(infra_http::DEFAULT_TIMEOUT),
            "http://127.0.0.1:9",
        ),
        bus: bus.clone(),
        flags: Arc::new(infra_flags::Flags::new(
            app.db.clone(),
            shared_entities::flag_catalog::CATALOG,
        )),
    };
    spend::seed_rate_cards(&spend_infra).await.unwrap();
    let spend_events = spend::events(&spend_infra);

    let failed = |wamid: &str, waba: &str, ts: i64, code: i64| MessageStatus {
        waba_id: waba.into(),
        phone_number_id: Some("2001".into()),
        wamid: wamid.into(),
        status: MessageStatusKind::Failed,
        timestamp: ts,
        recipient_country: Some("BR".into()),
        recipient_hash: None,
        pricing: None,
        template_id: None,
        errors: vec![MessageError {
            code,
            title: None,
            message: None,
            details: None,
        }],
    };
    let deliver = |status: &MessageStatus, id: &str| {
        Envelope::new(
            observation::event_types::MESSAGE_STATUS,
            observation::VERSION,
            status.timestamp,
            status,
        )
        .unwrap()
        .with_id(id)
        .workspace(&ws)
    };

    // Another error code on another WABA never counts.
    for i in 0..20 {
        let s = failed(&format!("other{i}"), "1002", T0 + i, 131_000);
        spend_events
            .handle(deliver(&s, &format!("other{i}")))
            .await
            .unwrap();
    }
    assert!(app.notifier.sent().is_empty());

    // 19 failures are below the default threshold; the 20th sends one Alert.
    for i in 0..19 {
        let s = failed(&format!("w{i}"), "1001", T0 + i, FREQUENCY_CAP_ERROR_CODE);
        spend_events
            .handle(deliver(&s, &format!("w{i}")))
            .await
            .unwrap();
    }
    assert!(app.notifier.sent().is_empty());
    let s = failed("w19", "1001", T0 + 19, FREQUENCY_CAP_ERROR_CODE);
    spend_events.handle(deliver(&s, "w19")).await.unwrap();
    assert_eq!(app.notifier.sent().len(), 1);
    let list = app.get("/alerts?type=frequency_cap", Some(OWNER)).await;
    let alerts = list.body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["type"], "frequency_cap");
    assert_eq!(alerts[0]["state"], "open");
}
