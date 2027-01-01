//! Seam 1: Webhook Data Mode onboarding and connection health, against the
//! fake Meta server. A Polling connection switches to Webhook mode with
//! the user's App ID + App Secret, gets its webhook URL and a verify token
//! (shown once), the app is subscribed to the WABA when Meta permits it,
//! and every WABA shows its health (last event, last poll, last error).

mod common;

use common::connections::{
    ANN, BEN, BEN_META_TOKEN, ConnectionsApp, META_APP_ID, META_APP_SECRET, META_TOKEN, Res, T0,
    WABA, WABA_2,
};
use infra_db::Query;
use infra_meta_graph::fake::FakeToken;
use ingest::data::coverage_impl::DbCoverageWatermarks;
use ingest::data::datasources::db_datasource::{
    ConnectedWabaRow, ConnectionHealthRow, MetaAppConnectionRow, connection_key,
};
use ingest::domain::entities::coverage_watermark::DataKind;
use ingest::domain::repositories::CoverageWatermarks;
use serde_json::{Value, json};
use shared_entities::flag_catalog::WEBHOOK_MODE;

const DAY: i64 = 86_400;

/// A signed-shape body for WABA 1001 (an unknown field: logged, ignored).
fn body_for(waba: &str) -> String {
    json!({
        "object": "whatsapp_business_account",
        "entry": [{ "id": waba, "changes": [{ "field": "account_update", "value": {} }] }]
    })
    .to_string()
}

async fn connected(app: &ConnectionsApp) -> String {
    app.workspace_of(ANN).await;
    let res = app.connect(ANN, META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    res.body["connection"]["id"].as_str().unwrap().to_owned()
}

async fn enable(app: &ConnectionsApp, id: &str, app_id: &str, secret: &str) -> Res {
    app.call(
        "PUT",
        &format!("/connections/{id}/webhook"),
        Some(ANN),
        Some(json!({ "app_id": app_id, "app_secret": secret })),
    )
    .await
}

async fn waba_health(app: &ConnectionsApp) -> Value {
    let res = app.list(ANN).await;
    assert_eq!(res.status, 200, "{}", res.raw);
    res.body["connections"][0]["wabas"][0]["health"].clone()
}

async fn verify(app: &ConnectionsApp, id: &str, token: &str) -> Res {
    app.call(
        "GET",
        &format!(
            "/webhooks/meta/{id}?hub.mode=subscribe&hub.verify_token={token}&hub.challenge=42"
        ),
        None,
        None,
    )
    .await
}

#[tokio::test]
async fn switching_to_webhook_mode_gives_url_and_verify_token_and_subscribes_the_app() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;

    let res = enable(&app, &id, META_APP_ID, META_APP_SECRET).await;
    assert_eq!(res.status, 200, "{}", res.raw);
    let verify_token = res.body["verify_token"].as_str().unwrap().to_owned();
    assert_eq!(verify_token.len(), 64);
    let connection = &res.body["connection"];
    assert_eq!(connection["data_mode"], "webhook");
    assert_eq!(
        connection["webhook"]["path"],
        format!("/webhooks/meta/{id}")
    );
    assert_eq!(connection["webhook"]["app_id"], META_APP_ID);
    assert_eq!(
        connection["wabas"][0]["health"]["subscription"],
        json!({ "status": "subscribed", "at": T0 })
    );
    assert_eq!(
        connection["wabas"][0]["health"]["state"],
        "awaiting_first_event"
    );
    assert_eq!(app.meta.subscribed_apps(WABA), vec![META_APP_ID.to_owned()]);

    // Neither the App Secret nor the verify token is stored or returned in plain text.
    assert!(!res.raw.contains(META_APP_SECRET));
    let row: MetaAppConnectionRow = app
        .db
        .table::<MetaAppConnectionRow>()
        .get(&connection_key(&id))
        .await
        .unwrap()
        .unwrap();
    let stored = serde_json::to_string(&row).unwrap();
    assert!(!stored.contains(META_APP_SECRET));
    assert!(!stored.contains(&verify_token));
    assert!(
        row.system_user_token.is_some(),
        "token kept for the Safety Poll"
    );
    let listed = app.list(ANN).await;
    assert!(!listed.raw.contains(&verify_token));

    // Meta's handshake with the shown verify token works.
    let handshake = verify(&app, &id, &verify_token).await;
    assert_eq!(handshake.status, 200);
    assert_eq!(handshake.raw, "42");
}

#[tokio::test]
async fn a_signed_event_makes_the_waba_healthy_with_its_last_event_time() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    enable(&app, &id, META_APP_ID, META_APP_SECRET).await;

    app.clock.advance(120);
    assert_eq!(
        app.post_webhook(&id, &body_for(WABA), META_APP_SECRET)
            .await,
        200
    );

    let health = waba_health(&app).await;
    assert_eq!(health["state"], "healthy");
    assert_eq!(health["last_event_at"], T0 + 120);
    assert_eq!(health["last_poll_at"], T0, "discovery at connect");
    assert_eq!(health["last_error"], Value::Null);
}

#[tokio::test]
async fn a_bad_signature_shows_as_the_last_error_until_a_good_event() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    enable(&app, &id, META_APP_ID, META_APP_SECRET).await;

    app.clock.advance(60);
    let status = app
        .post_webhook(&id, &body_for(WABA), "fake-wrong-app-secret-000")
        .await;
    assert_eq!(status, 401);
    let health = waba_health(&app).await;
    assert_eq!(health["state"], "failing");
    assert_eq!(
        health["last_error"],
        json!({ "code": "webhook_signature_invalid", "at": T0 + 60 })
    );

    app.clock.advance(60);
    assert_eq!(
        app.post_webhook(&id, &body_for(WABA), META_APP_SECRET)
            .await,
        200
    );
    let health = waba_health(&app).await;
    assert_eq!(health["state"], "healthy");
    assert_eq!(health["last_error"]["code"], "webhook_signature_invalid");
}

#[tokio::test]
async fn events_for_wabas_of_other_connections_are_not_shown() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    enable(&app, &id, META_APP_ID, META_APP_SECRET).await;
    assert_eq!(
        app.post_webhook(&id, &body_for("9999"), META_APP_SECRET)
            .await,
        200
    );
    let res = app.list(ANN).await;
    let wabas = res.body["connections"][0]["wabas"].as_array().unwrap();
    assert_eq!(wabas.len(), 1);
    assert_eq!(wabas[0]["health"]["last_event_at"], Value::Null);
}

#[tokio::test]
async fn a_wrong_app_secret_or_app_id_is_refused_before_anything_changes() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;

    let res = enable(&app, &id, META_APP_ID, "fake-wrong-app-secret-000").await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (422, Some("app_secret_invalid"))
    );
    let res = enable(&app, &id, META_APP_ID, "short").await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (422, Some("app_secret_invalid"))
    );
    let res = enable(&app, &id, "my-app", META_APP_SECRET).await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (422, Some("app_id_invalid"))
    );

    let listed = app.list(ANN).await;
    assert_eq!(listed.body["connections"][0]["data_mode"], "polling");
    assert_eq!(listed.body["connections"][0]["webhook"], Value::Null);
    assert!(app.meta.subscribed_apps(WABA).is_empty());
}

#[tokio::test]
async fn a_token_from_another_app_is_not_used_to_subscribe() {
    let app = ConnectionsApp::new().await;
    app.meta.add_app("4777", "fake-other-app-secret-01");
    let id = connected(&app).await;

    let res = enable(&app, &id, "4777", "fake-other-app-secret-01").await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"]["status"],
        "token_from_other_app"
    );
    assert!(
        !app.meta
            .requests()
            .iter()
            .any(|r| r.contains("subscribed_apps"))
    );
}

#[tokio::test]
async fn when_meta_refuses_the_subscription_the_user_can_retry_after_fixing_it() {
    let app = ConnectionsApp::new().await;
    app.meta
        .add_token(META_TOKEN, FakeToken::read_only(&[WABA]).cannot_subscribe());
    let id = connected(&app).await;

    let res = enable(&app, &id, META_APP_ID, META_APP_SECRET).await;
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"]["status"],
        "not_permitted"
    );

    app.meta
        .add_token(META_TOKEN, FakeToken::read_only(&[WABA]));
    app.clock.advance(300);
    let res = app
        .call(
            "POST",
            &format!("/connections/{id}/webhook/subscribe"),
            Some(ANN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"],
        json!({ "status": "subscribed", "at": T0 + 300 })
    );
    assert_eq!(app.meta.subscribed_apps(WABA), vec![META_APP_ID.to_owned()]);
}

#[tokio::test]
async fn a_new_verify_token_replaces_the_old_one() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    let old = enable(&app, &id, META_APP_ID, META_APP_SECRET).await.body["verify_token"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = app
        .call(
            "POST",
            &format!("/connections/{id}/webhook/verify-token"),
            Some(ANN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    let new = res.body["verify_token"].as_str().unwrap();
    assert_ne!(new, old);
    assert_eq!(verify(&app, &id, &old).await.status, 403);
    assert_eq!(verify(&app, &id, new).await.status, 200);
}

#[tokio::test]
async fn switching_back_to_polling_refuses_further_webhooks() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    let token = enable(&app, &id, META_APP_ID, META_APP_SECRET).await.body["verify_token"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = app
        .call(
            "DELETE",
            &format!("/connections/{id}/webhook"),
            Some(ANN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(res.body["connection"]["data_mode"], "polling");
    assert_eq!(res.body["connection"]["webhook"], Value::Null);
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"],
        Value::Null
    );
    assert_eq!(verify(&app, &id, &token).await.status, 404);
    assert_eq!(
        app.post_webhook(&id, &body_for(WABA), META_APP_SECRET)
            .await,
        404
    );

    // Webhook-only actions now answer 409.
    for (method, path) in [
        ("POST", format!("/connections/{id}/webhook/subscribe")),
        ("POST", format!("/connections/{id}/webhook/verify-token")),
        ("DELETE", format!("/connections/{id}/webhook")),
    ] {
        let res = app.call(method, &path, Some(ANN), None).await;
        assert_eq!(
            (res.status, res.body["code"].as_str()),
            (409, Some("webhook_not_enabled")),
            "{method} {path}"
        );
    }
}

#[tokio::test]
async fn switching_back_to_polling_marks_pricing_analytics_at_the_half_hour_floor() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(BEN).await;
    // BEN's token covers both WABAs: every WABA of the connection must get the mark.
    let res = app.connect(BEN, BEN_META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let id = res.body["connection"]["id"].as_str().unwrap().to_owned();
    let enabled = app
        .call(
            "PUT",
            &format!("/connections/{id}/webhook"),
            Some(BEN),
            Some(json!({ "app_id": META_APP_ID, "app_secret": META_APP_SECRET })),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.raw);

    // T0 is 10:00 UTC; 10:02:05 floors to 10:00 (the half-hour boundary).
    app.clock.advance(125);
    let res = app
        .call(
            "DELETE",
            &format!("/connections/{id}/webhook"),
            Some(BEN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    let coverage = DbCoverageWatermarks::new(app.db.clone());
    for waba in [WABA, WABA_2] {
        let marks = coverage
            .marks(waba, DataKind::PricingAnalytics)
            .await
            .unwrap();
        assert_eq!(marks.polled_at, Some(T0), "{waba}");
        assert!(marks.push.is_none(), "{waba}");
    }
}

#[tokio::test]
async fn switching_back_to_polling_marks_more_than_99_wabas() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(BEN).await;
    let res = app.connect(BEN, BEN_META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let id = res.body["connection"]["id"].as_str().unwrap().to_owned();
    let enabled = app
        .call(
            "PUT",
            &format!("/connections/{id}/webhook"),
            Some(BEN),
            Some(json!({ "app_id": META_APP_ID, "app_secret": META_APP_SECRET })),
        )
        .await;
    assert_eq!(enabled.status, 200, "{}", enabled.raw);

    // Grow the connection from 2 to 150 WABAs (beyond the transaction cap).
    let table = app.db.table::<ConnectedWabaRow>();
    for i in 0..148 {
        table
            .put(&ConnectedWabaRow {
                connection_id: id.clone(),
                waba_id: format!("200{i:03}"),
                workspace_id: ws.clone(),
                name: Some("Extra WABA".to_owned()),
                currency: Some("USD".to_owned()),
                timezone_id: Some("1".to_owned()),
                template_count: 0,
                discovered_at: T0,
            })
            .await
            .unwrap();
    }
    let wabas = table.query(Query::partition(&id)).await.unwrap().items;
    assert_eq!(wabas.len(), 150);

    // T0 is 10:00 UTC; 10:02:05 floors to 10:00 (the half-hour boundary).
    app.clock.advance(125);
    let res = app
        .call(
            "DELETE",
            &format!("/connections/{id}/webhook"),
            Some(BEN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(res.body["connection"]["data_mode"], "polling");

    let coverage = DbCoverageWatermarks::new(app.db.clone());
    for waba in &wabas {
        let marks = coverage
            .marks(&waba.waba_id, DataKind::PricingAnalytics)
            .await
            .unwrap();
        assert_eq!(marks.polled_at, Some(T0), "{}", waba.waba_id);
    }
}

#[tokio::test]
async fn polling_health_goes_stale_without_a_poll() {
    let app = ConnectionsApp::new().await;
    connected(&app).await;
    let health = waba_health(&app).await;
    assert_eq!(health["state"], "healthy");
    assert_eq!(health["last_poll_at"], T0);
    assert_eq!(health["subscription"], Value::Null);

    app.clock.advance(3 * DAY);
    assert_eq!(waba_health(&app).await["state"], "stale");

    // A token rotation reads the WABA again: a fresh poll.
    let res = app
        .call(
            "PUT",
            &format!(
                "/connections/{}/token",
                app.list(ANN).await.body["connections"][0]["id"]
                    .as_str()
                    .unwrap()
            ),
            Some(ANN),
            Some(json!({ "system_user_token": META_TOKEN })),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    let health = waba_health(&app).await;
    assert_eq!(health["state"], "healthy");
    assert_eq!(health["last_poll_at"], T0 + 3 * DAY);
}

#[tokio::test]
async fn webhook_routes_follow_the_webhook_mode_flag() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    let ws = app.workspace_of(ANN).await;
    app.set_flag(WEBHOOK_MODE, Some(&ws), Some(false)).await;

    let res = enable(&app, &id, META_APP_ID, META_APP_SECRET).await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (403, Some("feature_disabled"))
    );
    assert!(app.meta.requests().iter().all(|r| !r.contains("4000")));
    // Listing (with health) is not part of the flag.
    assert_eq!(app.list(ANN).await.status, 200);
}

#[tokio::test]
async fn only_the_owning_workspace_can_set_up_its_webhook() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    app.workspace_of(BEN).await;
    let res = app
        .call(
            "PUT",
            &format!("/connections/{id}/webhook"),
            Some(BEN),
            Some(json!({ "app_id": META_APP_ID, "app_secret": META_APP_SECRET })),
        )
        .await;
    assert_eq!(
        (res.status, res.body["code"].as_str()),
        (404, Some("connection_not_found"))
    );
    let res = app
        .call("PUT", &format!("/connections/{id}/webhook"), None, None)
        .await;
    assert_eq!(res.status, 401);
}

#[tokio::test]
async fn removing_a_connection_removes_its_health() {
    let app = ConnectionsApp::new().await;
    let id = connected(&app).await;
    enable(&app, &id, META_APP_ID, META_APP_SECRET).await;
    app.post_webhook(&id, &body_for(WABA), META_APP_SECRET)
        .await;
    let table = app.db.table::<ConnectionHealthRow>();
    assert!(
        !table
            .query(Query::partition(&id))
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let res = app
        .call("DELETE", &format!("/connections/{id}"), Some(ANN), None)
        .await;
    assert_eq!(res.status, 204);
    assert!(
        table
            .query(Query::partition(&id))
            .await
            .unwrap()
            .items
            .is_empty()
    );
}
