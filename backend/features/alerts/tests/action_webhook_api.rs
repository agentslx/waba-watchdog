//! Seam 1: Action Webhook Channels over HTTP and SNS against a fake
//! receiver (wiremock, sent to by the real `ActionWebhook` notifier): the
//! signing secret is shown once and rotates, every POST carries a valid
//! HMAC signature over the raw body, the payload is the versioned advisory
//! schema, retries go through the outbox, flag `action_webhook`.

mod common;

use alerts::domain::entities::action_webhook::{VerifyError, verify};
use common::seam1::*;
use common::{T0, applied};
use infra_event_bus::Envelope;
use serde_json::{Value, json};
use shared_entities::phone_quality::{self, PhoneQualityChanged, QualityChangeKind, QualityRating};
use shared_entities::reclassification::ReclassificationDetected;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

const HOOK: &str = "/webhook/n8n-3f2a";
const DOWN: &str = "/webhook/down";

struct Received {
    body: String,
    timestamp: String,
    signature: String,
    event: String,
    delivery: String,
}

impl TestApp {
    async fn received(&self, p: &str) -> Vec<Received> {
        let header = |r: &wiremock::Request, n: &str| {
            r.headers
                .get(n)
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default()
        };
        self.server()
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.url.path() == p)
            .map(|r| {
                assert_eq!(header(&r, "content-type"), "application/json");
                Received {
                    body: String::from_utf8(r.body.clone()).unwrap(),
                    timestamp: header(&r, "x-watchdog-timestamp"),
                    signature: header(&r, "x-watchdog-signature"),
                    event: header(&r, "x-watchdog-event"),
                    delivery: header(&r, "x-watchdog-delivery"),
                }
            })
            .collect()
    }

    async fn add_hook(&self, p: &str) -> (String, String) {
        let res = self
            .send_json(
                "POST",
                "/alerts/channels",
                Some(OWNER),
                json!({"kind": "action_webhook", "name": "n8n", "webhook_url": format!("{}{p}", self.server().uri())}),
            )
            .await;
        assert_eq!(res.status, 201, "{}", res.body);
        (
            res.body["channel"]["id"].as_str().unwrap().to_owned(),
            res.body["signing_secret"].as_str().unwrap().to_owned(),
        )
    }
}

fn for_ws(mut s: ReclassificationDetected, ws: &str) -> ReclassificationDetected {
    s.workspace_id = ws.to_owned();
    s
}

async fn setup() -> (TestApp, String) {
    let app = channels_app().await;
    let ws = app.sign_up().await;
    Mock::given(method("POST"))
        .and(path(HOOK))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(app.server())
        .await;
    Mock::given(method("POST"))
        .and(path(DOWN))
        .respond_with(ResponseTemplate::new(503).set_body_string("busy"))
        .mount(app.server())
        .await;
    (app, ws)
}

#[tokio::test]
async fn an_alert_reaches_the_action_webhook_signed_with_its_secret() {
    let (app, ws) = setup().await;
    let (id, secret) = app.add_hook(HOOK).await;
    assert!(
        secret.starts_with("whsec_") && secret.len() == 70,
        "{secret}"
    );

    // The secret and the URL never come back after creation.
    let list = app.get("/alerts/channels", Some(OWNER)).await;
    let raw = list.body.to_string();
    assert!(!raw.contains(&secret) && !raw.contains("n8n-3f2a"), "{raw}");
    let c = &list.body["channels"][1];
    assert_eq!(c["kind"], "action_webhook");
    assert!(
        c["target"].as_str().unwrap().ends_with("/…3f2a"),
        "{}",
        c["target"]
    );
    let renamed = app
        .send_json(
            "PATCH",
            &format!("/alerts/channels/{id}"),
            Some(OWNER),
            json!({"name": "Make"}),
        )
        .await;
    assert_eq!(renamed.status, 200);
    assert!(renamed.body.get("signing_secret").is_none());

    app.clock.set(T0 + 30);
    app.deliver_sns(&envelope(&for_ws(applied(2), &ws))).await;

    let got = app.received(HOOK).await;
    assert_eq!(got.len(), 1);
    let r = &got[0];
    assert_eq!(r.timestamp, (T0 + 30).to_string());
    assert_eq!(
        verify(&secret, &r.timestamp, &r.signature, &r.body, T0 + 30),
        Ok(())
    );
    assert_eq!(
        verify("whsec_wrong", &r.timestamp, &r.signature, &r.body, T0 + 30),
        Err(VerifyError::Mismatch)
    );
    assert_eq!(r.event, "alert.opened");
    let p: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(r.delivery, p["id"].as_str().unwrap());
    assert_eq!(p["schema_version"], 1);
    assert_eq!(p["advisory"], true);
    assert_eq!(p["workspace_id"], ws.as_str());
    assert_eq!(p["suggested_action"]["action"], "pause");
    assert_eq!(p["scope"]["waba_id"], "1001");
    assert_eq!(p["scope"]["template_id"], "3001");
    assert_eq!(p["alert"]["type"], "reclassification_applied");
    assert!(
        p["alert"]["url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{APP_URL}/en/alerts/view/?id="))
    );

    // Delivered: shown on the Alert as any Channel.
    let alert_id = p["alert"]["id"].as_str().unwrap();
    let detail = app
        .get(&format!("/alerts/{alert_id}?locale=en"), Some(OWNER))
        .await;
    let deliveries = detail.body["deliveries"].as_array().unwrap();
    let ours = deliveries
        .iter()
        .find(|d| d["channel_id"] == id.as_str())
        .unwrap_or_else(|| panic!("{deliveries:?}"));
    assert_eq!(ours["status"], "delivered");
}

#[tokio::test]
async fn a_quality_downgrade_reaches_the_action_webhook_scoped_to_the_phone_number() {
    let (app, ws) = setup().await;
    let (_, secret) = app.add_hook(HOOK).await;
    let down = PhoneQualityChanged {
        workspace_id: ws.clone(),
        waba_id: "1001".into(),
        phone_number_id: "2001".into(),
        display_phone_number: Some("+1 555-0100".into()),
        verified_name: Some("Acme".into()),
        kind: QualityChangeKind::Downgrade,
        from_rating: Some(QualityRating::Yellow),
        to_rating: QualityRating::Red,
        detected_at: T0,
        revision: 2,
        first_seen: false,
    };
    let env = Envelope::new(
        phone_quality::event_types::PHONE_QUALITY_CHANGED,
        phone_quality::VERSION,
        down.detected_at,
        &down,
    )
    .unwrap()
    .with_id(down.event_id())
    .workspace(&ws);
    app.clock.set(T0 + 30);
    app.deliver_sns(&env).await;

    let got = app.received(HOOK).await;
    assert_eq!(got.len(), 1);
    let r = &got[0];
    assert_eq!(
        verify(&secret, &r.timestamp, &r.signature, &r.body, T0 + 30),
        Ok(())
    );
    let p: Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(p["alert"]["type"], "quality_downgrade");
    assert_eq!(
        p["suggested_action"],
        json!({"action": "review", "target": "phone_number", "reason": "quality_dropped_to_red"})
    );
    assert_eq!(p["scope"]["phone_number_id"], "2001");
    assert_eq!(p["scope"]["template_id"], Value::Null);
    assert_eq!(p["facts"]["to_quality"], "RED");
}

#[tokio::test]
async fn send_test_is_signed_and_a_rotated_secret_replaces_the_old_one() {
    let (app, _ws) = setup().await;
    let (id, old) = app.add_hook(HOOK).await;
    let res = app
        .post(&format!("/alerts/channels/{id}/test"), Some(OWNER))
        .await;
    assert_eq!(res.body["status"], "delivered", "{}", res.body);

    let rotated = app
        .post(
            &format!("/alerts/channels/{id}/signing-secret"),
            Some(OWNER),
        )
        .await;
    assert_eq!(rotated.status, 200, "{}", rotated.body);
    let new = rotated.body["signing_secret"].as_str().unwrap().to_owned();
    assert_ne!(new, old);
    assert_eq!(rotated.body["channel"]["id"], id.as_str());

    app.clock.advance(60);
    app.post(&format!("/alerts/channels/{id}/test"), Some(OWNER))
        .await;
    let got = app.received(HOOK).await;
    assert_eq!(got.len(), 2);
    let (first, second) = (&got[0], &got[1]);
    assert_eq!(first.event, "test");
    let p: Value = serde_json::from_str(&first.body).unwrap();
    assert_eq!(p["event"], "test");
    assert_eq!(p["suggested_action"]["action"], "none");
    let at = |r: &Received| r.timestamp.parse::<i64>().unwrap();
    assert_eq!(
        verify(
            &old,
            &first.timestamp,
            &first.signature,
            &first.body,
            at(first)
        ),
        Ok(())
    );
    assert_eq!(
        verify(
            &new,
            &second.timestamp,
            &second.signature,
            &second.body,
            at(second)
        ),
        Ok(())
    );
    assert_eq!(
        verify(
            &old,
            &second.timestamp,
            &second.signature,
            &second.body,
            at(second)
        ),
        Err(VerifyError::Mismatch)
    );

    // Only Action Webhooks have a secret.
    let mail = app
        .send_json(
            "POST",
            "/alerts/channels",
            Some(OWNER),
            json!({"kind": "email", "name": "Ops", "email": "ops@acme.example"}),
        )
        .await;
    assert!(mail.body.get("signing_secret").is_none());
    let mail_id = mail.body["channel"]["id"].as_str().unwrap();
    let res = app
        .post(
            &format!("/alerts/channels/{mail_id}/signing-secret"),
            Some(OWNER),
        )
        .await;
    assert_eq!(res.status, 409);
    assert_eq!(res.body["code"], "channel_not_editable");
}

#[tokio::test]
async fn internal_urls_are_refused_and_a_down_receiver_is_retried_with_a_fresh_signature() {
    let (app, ws) = setup().await;
    // Without the test relaxation the fake server (127.0.0.1) is refused too.
    let mut strict = app.infra.clone();
    strict.unchecked_webhook_urls = false;
    for url in [
        format!("{}{HOOK}", app.server().uri()),
        "http://n8n.acme.example/x".to_owned(),
        "https://169.254.169.254/latest/meta-data".to_owned(),
        "https://localhost/x".to_owned(),
    ] {
        let res = infra_runtime::testing::send(
            alerts::app(strict.clone()),
            axum::http::Request::builder()
                .method("POST")
                .uri("/alerts/channels")
                .header("authorization", format!("Bearer {OWNER}"))
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    json!({"kind": "action_webhook", "name": "x", "webhook_url": url}).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(res.status.as_u16(), 400, "{url}: {}", res.body);
        assert!(res.body.contains("invalid_webhook_url"), "{}", res.body);
    }

    let (_id, secret) = app.add_hook(DOWN).await;
    app.deliver_sns(&envelope(&for_ws(applied(2), &ws))).await;
    app.clock.advance(61);
    app.run_schedule().await;
    let got = app.received(DOWN).await;
    assert_eq!(got.len(), 2, "first attempt + one retry");
    assert_eq!(got[0].delivery, got[1].delivery, "stable id across retries");
    assert_ne!(
        got[0].timestamp, got[1].timestamp,
        "signed again per attempt"
    );
    for r in &got {
        let at = r.timestamp.parse().unwrap();
        assert_eq!(
            verify(&secret, &r.timestamp, &r.signature, &r.body, at),
            Ok(())
        );
    }
}

#[tokio::test]
async fn flag_off_refuses_new_action_webhooks_and_skips_their_deliveries() {
    let (app, ws) = setup().await;
    let (id, _secret) = app.add_hook(HOOK).await;
    app.set_flag("action_webhook", &ws, Some(false)).await;

    let res = app
        .send_json(
            "POST",
            "/alerts/channels",
            Some(OWNER),
            json!({"kind": "action_webhook", "name": "x", "webhook_url": format!("{}{HOOK}", app.server().uri())}),
        )
        .await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body["code"], "feature_disabled");
    let res = app
        .post(
            &format!("/alerts/channels/{id}/signing-secret"),
            Some(OWNER),
        )
        .await;
    assert_eq!(res.status, 403);

    app.deliver_sns(&envelope(&for_ws(applied(2), &ws))).await;
    assert!(app.received(HOOK).await.is_empty());
    // Other Channels still work (owner email).
    assert_eq!(app.notifier.sent().len(), 1);
}
