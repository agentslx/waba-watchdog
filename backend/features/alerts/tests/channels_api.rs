//! Seam 1: Channels over HTTP and SNS against fake channel servers
//! (wiremock as Slack, Discord and the Telegram Bot API, sent to by the
//! real notifier impls): CRUD with masked webhook URLs, routing per Alert
//! type, per-Channel language, retries with backoff until failed (visible
//! on the Alert and in admin health), 'send test', Telegram chat linking,
//! flag `alert_channels`.

mod common;

use common::seam1::*;
use common::{T0, applied, impending};
use infra_notifier::Destination;
use serde_json::{Value, json};
use shared_entities::reclassification::ReclassificationDetected;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, ResponseTemplate};

const SLACK_OK: &str = "/services/T0/B0/okTOKEN1";
const SLACK_DOWN: &str = "/services/T0/B0/downTOK2";
const DISCORD_OK: &str = "/api/webhooks/42/discTOK3";

fn for_ws(mut s: ReclassificationDetected, ws: &str) -> ReclassificationDetected {
    s.workspace_id = ws.to_owned();
    s
}

async fn setup() -> (TestApp, String) {
    let app = channels_app().await;
    let ws = app.sign_up().await;
    let server = app.server();
    for (p, status) in [(SLACK_OK, 200), (DISCORD_OK, 204)] {
        Mock::given(method("POST"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(status).set_body_string("ok"))
            .mount(server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path(SLACK_DOWN))
        .respond_with(ResponseTemplate::new(503).set_body_string("upstream down"))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/bot{BOT_TOKEN}/sendMessage")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": {}})))
        .mount(server)
        .await;
    (app, ws)
}

impl TestApp {
    fn url(&self, p: &str) -> String {
        format!("{}{p}", self.server().uri())
    }

    async fn add(&self, body: Value) -> Res {
        self.send_json("POST", "/alerts/channels", Some(OWNER), body)
            .await
    }

    async fn add_ok(&self, body: Value) -> String {
        let res = self.add(body).await;
        assert_eq!(res.status, 201, "{}", res.body);
        res.body["channel"]["id"].as_str().unwrap().to_owned()
    }

    /// Bodies the fake server got on `p`.
    async fn bodies(&self, p: &str) -> Vec<Value> {
        self.server()
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.url.path() == p)
            .map(|r| r.body_json().unwrap())
            .collect()
    }
}

#[tokio::test]
async fn members_manage_channels_and_webhook_urls_never_come_back() {
    let (app, _ws) = setup().await;
    let slack_url = app.url(SLACK_OK);
    let id = app
        .add_ok(json!({
            "kind": "slack", "name": "#ops", "webhook_url": slack_url,
            "locale": "vi", "alert_types": ["reclassification_applied"]
        }))
        .await;

    let list = app.get("/alerts/channels", Some(OWNER)).await;
    assert_eq!(list.status, 200, "{}", list.body);
    let raw = list.body.to_string();
    assert!(!raw.contains("okTOKEN1"), "webhook URL leaked: {raw}");
    let channels = list.body["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0]["id"], "owner-email");
    assert_eq!(channels[0]["owner"], true);
    assert_eq!(channels[0]["target"], OWNER_EMAIL);
    assert_eq!(channels[0]["alert_types"], Value::Null);
    assert_eq!(channels[1]["id"], id.as_str());
    assert_eq!(channels[1]["kind"], "slack");
    assert_eq!(channels[1]["name"], "#ops");
    assert_eq!(channels[1]["locale"], "vi");
    assert_eq!(
        channels[1]["alert_types"],
        json!(["reclassification_applied"])
    );
    assert!(
        channels[1]["target"].as_str().unwrap().ends_with("/…KEN1"),
        "{}",
        channels[1]["target"]
    );
    assert_eq!(list.body["telegram"]["available"], true);
    assert_eq!(list.body["max"], 20);

    let changed = app
        .send_json(
            "PATCH",
            &format!("/alerts/channels/{id}"),
            Some(OWNER),
            json!({"name": "#alerts", "locale": null, "alert_types": null}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert_eq!(changed.body["channel"]["name"], "#alerts");
    assert_eq!(changed.body["channel"]["locale"], Value::Null);
    assert_eq!(changed.body["channel"]["alert_types"], Value::Null);

    let owner = app
        .send_json(
            "PATCH",
            "/alerts/channels/owner-email",
            Some(OWNER),
            json!({"name": "Boss"}),
        )
        .await;
    assert_eq!(owner.status, 409);
    assert_eq!(owner.body["code"], "channel_not_editable");
    let gone = app
        .delete("/alerts/channels/owner-email", Some(OWNER))
        .await;
    assert_eq!(gone.body["code"], "channel_not_removable");

    let del = app
        .delete(&format!("/alerts/channels/{id}"), Some(OWNER))
        .await;
    assert_eq!(del.status, 204);
    let list = app.get("/alerts/channels", Some(OWNER)).await;
    assert_eq!(list.body["channels"].as_array().unwrap().len(), 1);
    let missing = app
        .delete(&format!("/alerts/channels/{id}"), Some(OWNER))
        .await;
    assert_eq!(missing.status, 404);
}

#[tokio::test]
async fn bad_channels_are_refused() {
    let (app, _ws) = setup().await;
    let cases = [
        (
            json!({"kind": "slack", "name": "S", "webhook_url": "hooks.slack.com/services/T/B/X"}),
            400,
            "invalid_webhook_url",
        ),
        (
            json!({"kind": "slack", "name": "S", "webhook_url": "file:///etc/passwd"}),
            400,
            "invalid_webhook_url",
        ),
        (
            json!({"kind": "pager", "name": "P", "email": "a@acme.example"}),
            400,
            "invalid_channel",
        ),
        (
            json!({"kind": "email", "name": "E", "email": "a@acme.example", "webhook_url": "x"}),
            400,
            "invalid_channel",
        ),
        (
            json!({"kind": "email", "name": "E", "email": "nope"}),
            400,
            "invalid_email",
        ),
        (
            json!({"kind": "email", "name": "E", "email": "a@acme.example", "locale": "de"}),
            400,
            "invalid_locale",
        ),
        (
            json!({"kind": "telegram", "name": "T", "telegram_link": "00000000000000000000000000000000"}),
            404,
            "telegram_link_not_found",
        ),
        (json!({"kind": "email"}), 400, "invalid_body"),
    ];
    for (body, status, code) in cases {
        let res = app.add(body.clone()).await;
        assert_eq!(res.status, status, "{body}: {}", res.body);
        assert_eq!(res.body["code"], code, "{body}");
    }
}

#[tokio::test]
async fn the_real_url_guard_applies_outside_tests() {
    // `app()` keeps the production URL check: only the Slack host passes.
    let app = app();
    app.sign_up().await;
    let res = app
        .send_json(
            "POST",
            "/alerts/channels",
            Some(OWNER),
            json!({"kind": "slack", "name": "S", "webhook_url": "http://127.0.0.1:9/services/a/b/c"}),
        )
        .await;
    assert_eq!(res.body["code"], "invalid_webhook_url");
    let ok = app
        .send_json(
            "POST",
            "/alerts/channels",
            Some(OWNER),
            json!({"kind": "slack", "name": "S", "webhook_url": "https://hooks.slack.com/services/T/B/X"}),
        )
        .await;
    assert_eq!(ok.status, 201, "{}", ok.body);
    // No bot configured: Telegram is unavailable.
    let list = app.get("/alerts/channels", Some(OWNER)).await;
    assert_eq!(list.body["telegram"]["available"], false);
    let link = app
        .post("/alerts/channels/telegram/links", Some(OWNER))
        .await;
    assert_eq!(link.status, 503);
    assert_eq!(link.body["code"], "telegram_unavailable");
}

#[tokio::test]
async fn each_alert_type_goes_to_its_channels_in_each_channel_language() {
    let (app, ws) = setup().await;
    app.add_ok(json!({
        "kind": "slack", "name": "#ops", "webhook_url": app.url(SLACK_OK),
        "locale": "vi", "alert_types": ["reclassification_applied"]
    }))
    .await;
    app.add_ok(json!({
        "kind": "discord", "name": "Equipo", "webhook_url": app.url(DISCORD_OK),
        "locale": "es-419"
    }))
    .await;
    app.add_ok(json!({
        "kind": "email", "name": "Ops team", "email": "ops@acme.example",
        "alert_types": []
    }))
    .await;
    let owner = app
        .send_json(
            "PATCH",
            "/alerts/channels/owner-email",
            Some(OWNER),
            json!({"alert_types": ["reclassification_impending"]}),
        )
        .await;
    assert_eq!(owner.status, 200, "{}", owner.body);

    // Impending: owner email + Discord (every type); not Slack, not the
    // paused email recipient.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    let emails = app.notifier.sent();
    assert_eq!(emails.len(), 1);
    assert_eq!(
        emails[0].0,
        Destination::Email {
            to: OWNER_EMAIL.into()
        }
    );
    // Owner email footer stays the owner's; Discord says why it gets it.
    assert!(
        emails[0]
            .1
            .body
            .contains("own this WABA Watchdog Workspace")
    );
    let discord = app.bodies(DISCORD_OK).await;
    assert_eq!(discord.len(), 1);
    let embed = &discord[0]["embeds"][0];
    assert!(
        embed["title"]
            .as_str()
            .unwrap()
            .starts_with("Reclasificación próxima"),
        "{embed}"
    );
    let desc = embed["description"].as_str().unwrap();
    assert!(desc.contains("canal se agregó"), "{desc}");
    assert!(
        desc.contains("https://app.watchdog.example/es-419/alerts/view/?id="),
        "{desc}"
    );
    assert!(app.bodies(SLACK_OK).await.is_empty());

    // Applied: Slack in Vietnamese + Discord; the owner email is not routed.
    app.deliver_sns(&envelope(&for_ws(applied(4), &ws))).await;
    assert_eq!(app.notifier.sent().len(), 1);
    let slack = app.bodies(SLACK_OK).await;
    assert_eq!(slack.len(), 1);
    assert!(
        slack[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("Mẫu tin nhắn đã bị phân loại lại"),
        "{}",
        slack[0]
    );
    assert_eq!(app.bodies(DISCORD_OK).await.len(), 2);

    // The Alert shows a delivery per routed Channel, with names.
    let list = app
        .get("/alerts?type=reclassification_applied", Some(OWNER))
        .await;
    let id = list.body["alerts"][0]["id"].as_str().unwrap().to_owned();
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    let mut names: Vec<String> = d.body["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| format!("{}:{}:{}", x["channel"], x["channel_name"], x["status"]))
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "\"discord\":\"Equipo\":\"delivered\"",
            "\"slack\":\"#ops\":\"delivered\""
        ]
    );
}

#[tokio::test]
async fn a_failing_channel_is_retried_with_backoff_then_shown_as_failed() {
    let (app, ws) = setup().await;
    app.add_ok(json!({"kind": "slack", "name": "#down", "webhook_url": app.url(SLACK_DOWN)}))
        .await;
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    let id = app.get("/alerts", Some(OWNER)).await.body["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let slack = |d: &Res| -> Value {
        d.body["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["channel"] == "slack")
            .cloned()
            .unwrap()
    };
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    let s = slack(&d);
    assert_eq!(s["status"], "pending");
    assert_eq!(s["attempts"], 1);
    assert_eq!(s["next_attempt_at"], T0 + 60);
    assert!(s["last_error"].as_str().unwrap().contains("503"));

    // Before the backoff: nothing new.
    app.clock.set(T0 + 30);
    app.run_schedule().await;
    assert_eq!(app.bodies(SLACK_DOWN).await.len(), 1);

    for at in [60, 60 + 300, 360 + 1800, 2160 + 7200, 9360 + 21_600] {
        app.clock.set(T0 + at);
        app.run_schedule().await;
    }
    assert_eq!(app.bodies(SLACK_DOWN).await.len(), 6);
    let d = app.get(&format!("/alerts/{id}"), Some(OWNER)).await;
    let s = slack(&d);
    assert_eq!(s["status"], "failed");
    assert_eq!(s["attempts"], 6);
    assert_eq!(s["next_attempt_at"], Value::Null);
    assert_eq!(s["channel_name"], "#down");
    // The owner email went through.
    let owner = d.body["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["channel_id"] == "owner-email")
        .cloned()
        .unwrap();
    assert_eq!(owner["status"], "delivered");

    // Admin health counts it once.
    let health =
        infra_health::HealthCounters::new(app.db.clone(), std::sync::Arc::new(app.clock.clone()));
    let days = health.days(2).await.unwrap();
    let total: i64 = days
        .iter()
        .map(|d| d.count(infra_health::counters::DELIVERY_FAILED))
        .sum();
    assert_eq!(total, 1);
    // No more attempts.
    app.clock.set(T0 + 100_000);
    app.run_schedule().await;
    assert_eq!(app.bodies(SLACK_DOWN).await.len(), 6);
}

#[tokio::test]
async fn a_removed_channel_is_skipped_not_failed() {
    let (app, ws) = setup().await;
    let id = app
        .add_ok(json!({"kind": "slack", "name": "#down", "webhook_url": app.url(SLACK_DOWN)}))
        .await;
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    app.delete(&format!("/alerts/channels/{id}"), Some(OWNER))
        .await;
    app.clock.set(T0 + 60);
    app.run_schedule().await;
    let alert = app.get("/alerts", Some(OWNER)).await.body["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let d = app.get(&format!("/alerts/{alert}"), Some(OWNER)).await;
    let s = d.body["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["channel"] == "slack")
        .cloned()
        .unwrap();
    assert_eq!(s["status"], "skipped");
    assert_eq!(s["channel_name"], Value::Null);
}

#[tokio::test]
async fn send_test_reaches_the_channel_once_per_cooldown_and_reports_failures() {
    let (app, _ws) = setup().await;
    let ok = app
        .add_ok(json!({"kind": "discord", "name": "Equipo", "webhook_url": app.url(DISCORD_OK), "locale": "pt-BR"}))
        .await;
    let res = app
        .post(&format!("/alerts/channels/{ok}/test"), Some(OWNER))
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["status"], "delivered");
    let sent = app.bodies(DISCORD_OK).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["embeds"][0]["title"],
        "Mensagem de teste do WABA Watchdog"
    );
    assert!(
        sent[0]["embeds"][0]["description"]
            .as_str()
            .unwrap()
            .contains("https://app.watchdog.example/pt-BR/alerts/channels/")
    );

    let again = app
        .post(&format!("/alerts/channels/{ok}/test"), Some(OWNER))
        .await;
    assert_eq!(again.status, 429);
    assert_eq!(again.body["code"], "channel_test_cooldown");

    let down = app
        .add_ok(json!({"kind": "slack", "name": "#down", "webhook_url": app.url(SLACK_DOWN)}))
        .await;
    let res = app
        .post(&format!("/alerts/channels/{down}/test"), Some(OWNER))
        .await;
    assert_eq!(res.body["status"], "failed");
    assert_eq!(res.body["retryable"], true);
    assert!(res.body["reason"].as_str().unwrap().contains("503"));
    assert!(!res.body.to_string().contains("downTOK2"));

    // The owner email too, in the owner's language.
    app.set_language("id").await;
    let res = app
        .post("/alerts/channels/owner-email/test", Some(OWNER))
        .await;
    assert_eq!(res.body["status"], "delivered");
    let (to, n) = app.notifier.sent().pop().unwrap();
    assert_eq!(
        to,
        Destination::Email {
            to: OWNER_EMAIL.into()
        }
    );
    assert_eq!(n.title, "Pesan uji dari WABA Watchdog");
}

#[tokio::test]
async fn a_telegram_chat_is_linked_with_a_one_time_code() {
    let (app, ws) = setup().await;
    let link = app
        .post("/alerts/channels/telegram/links", Some(OWNER))
        .await;
    assert_eq!(link.status, 201, "{}", link.body);
    let code = link.body["code"].as_str().unwrap().to_owned();
    assert_eq!(
        link.body["chat_url"],
        format!("https://t.me/{BOT_USERNAME}?start={code}")
    );
    assert_eq!(
        link.body["group_url"],
        format!("https://t.me/{BOT_USERNAME}?startgroup={code}")
    );
    assert_eq!(link.body["expires_at"], T0 + 1800);

    // Nobody sent it yet.
    let updates = format!("/bot{BOT_TOKEN}/getUpdates");
    let empty = Mock::given(method("POST"))
        .and(path(updates.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": []})))
        .mount_as_scoped(app.server())
        .await;
    let check = format!("/alerts/channels/telegram/links/{code}");
    let pending = app.get(&check, Some(OWNER)).await;
    assert_eq!(pending.body["status"], "pending");
    let early = app
        .add(json!({"kind": "telegram", "name": "Ops", "telegram_link": code}))
        .await;
    assert_eq!(early.status, 409);
    assert_eq!(early.body["code"], "telegram_link_pending");
    drop(empty);

    // The group sends `/start@bot <code>` (plus noise from elsewhere).
    Mock::given(method("POST"))
        .and(path(updates.clone()))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": [
                {"update_id": 900, "message": {"message_id": 1, "text": "hello",
                    "chat": {"id": 5, "type": "private", "first_name": "X"}}},
                {"update_id": 901, "message": {"message_id": 2,
                    "text": format!("/start@{BOT_USERNAME} {code}"),
                    "chat": {"id": -1009876543210_i64, "type": "supergroup", "title": "Ops room"}}}
            ]})),
        )
        .mount(app.server())
        .await;
    let linked = app.get(&check, Some(OWNER)).await;
    assert_eq!(linked.body["status"], "linked", "{}", linked.body);
    assert_eq!(linked.body["chat_title"], "Ops room");

    let id = app
        .add_ok(
            json!({"kind": "telegram", "name": "Ops", "telegram_link": code, "locale": "zh-CN"}),
        )
        .await;
    let list = app.get("/alerts/channels", Some(OWNER)).await;
    assert_eq!(list.body["channels"][1]["target"], "Ops room");
    // One-time: the code is used up.
    let reuse = app
        .add(json!({"kind": "telegram", "name": "Again", "telegram_link": code}))
        .await;
    assert_eq!(reuse.body["code"], "telegram_link_not_found");

    // An Alert reaches the chat, in Chinese.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    let msgs = app.bodies(&format!("/bot{BOT_TOKEN}/sendMessage")).await;
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["chat_id"], "-1009876543210");
    assert!(
        msgs[0]["text"].as_str().unwrap().contains("告警"),
        "{}",
        msgs[0]
    );
    let _ = id;

    // Another Workspace cannot see the code.
    let other = app.get(&check, Some(STRANGER)).await;
    assert_ne!(other.status, 200);
}

#[tokio::test]
async fn telegram_link_offsets_move_forward() {
    let (app, _ws) = setup().await;
    let updates = format!("/bot{BOT_TOKEN}/getUpdates");
    Mock::given(method("POST"))
        .and(path_regex(r"^/bot.*/getUpdates$"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ok": true, "result": [
                {"update_id": 77, "message": {"message_id": 1, "text": "hi",
                    "chat": {"id": 5, "type": "private", "first_name": "X"}}}
            ]})),
        )
        .mount(app.server())
        .await;
    let link = app
        .post("/alerts/channels/telegram/links", Some(OWNER))
        .await;
    let code = link.body["code"].as_str().unwrap().to_owned();
    let check = format!("/alerts/channels/telegram/links/{code}");
    app.get(&check, Some(OWNER)).await;
    app.get(&check, Some(OWNER)).await;
    let reads = app.bodies(&updates).await;
    assert_eq!(reads.len(), 2);
    assert_eq!(reads[0]["offset"], Value::Null);
    assert_eq!(reads[1]["offset"], 78);
}

#[tokio::test]
async fn channels_need_sign_in_and_the_flag() {
    let (app, ws) = setup().await;
    let anon = app.get("/alerts/channels", None).await;
    assert_eq!(anon.status, 401);
    app.add_ok(json!({"kind": "discord", "name": "Equipo", "webhook_url": app.url(DISCORD_OK)}))
        .await;

    app.set_flag("alert_channels", &ws, Some(false)).await;
    let off = app.get("/alerts/channels", Some(OWNER)).await;
    assert_eq!(off.status, 403);
    assert_eq!(off.body["code"], "feature_disabled");
    // Off: Alerts still reach the owner email, not the added Channels.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    assert_eq!(app.notifier.sent().len(), 1);
    assert!(app.bodies(DISCORD_OK).await.is_empty());
}
