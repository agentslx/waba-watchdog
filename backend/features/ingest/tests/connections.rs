//! Seam 1: Meta App Connections in Polling mode (`/connections`), against
//! the fake Meta Graph server. Token validated against the WABA before
//! saving, stored sealed, only its last 4 characters ever returned; a WABA
//! belongs to at most one Workspace; discovery of WABAs, Phone Numbers and
//! Templates; currency suggestion; rotate and remove.

mod common;

use common::connections::{
    ANN, BEN, BEN_META_TOKEN, ConnectionsApp, META_TOKEN, META_TOKEN_2, NEWBIE, WABA, WABA_2,
};
use infra_db::Query;
use infra_meta_graph::fake::FakeToken;
use ingest::data::datasources::db_datasource::{
    CONNECTIONS_BY_WORKSPACE, MetaAppConnectionRow, WabaClaimRow, WabaTemplateRow,
};
use serde_json::json;
use shared_entities::workspace::{CurrencySuggested, event_types};

async fn stored_connections(app: &ConnectionsApp, workspace_id: &str) -> Vec<MetaAppConnectionRow> {
    app.db
        .table::<MetaAppConnectionRow>()
        .query(Query::index(CONNECTIONS_BY_WORKSPACE, workspace_id))
        .await
        .unwrap()
        .items
}

#[tokio::test]
async fn connect_discovers_wabas_phone_numbers_and_templates() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;

    let res = app.connect(ANN, META_TOKEN).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let c = &res.body["connection"];
    assert_eq!(c["data_mode"], "polling");
    assert_eq!(c["token_last4"], "abcd");
    assert_eq!(res.body["read_only"], true);
    let waba = &c["wabas"][0];
    assert_eq!(c["wabas"].as_array().unwrap().len(), 1);
    assert_eq!(waba["id"], WABA, "Meta ids stay strings");
    assert_eq!(waba["name"], "Acme Support");
    assert_eq!(waba["currency"], "EUR");
    assert_eq!(waba["template_count"], 3);
    let phones = waba["phone_numbers"].as_array().unwrap();
    assert_eq!(phones.len(), 2);
    assert_eq!(phones[0]["id"], "2001");
    assert_eq!(phones[0]["display_phone_number"], "+1 555-0100");
    assert_eq!(phones[0]["quality_rating"], "GREEN");

    let list = app.list(ANN).await;
    assert_eq!(list.status, 200);
    assert_eq!(list.body["connections"][0], *c);

    // Templates are stored under their WABA.
    let templates = app
        .db
        .table::<WabaTemplateRow>()
        .query(Query::partition(WABA))
        .await
        .unwrap()
        .items;
    let mut names: Vec<_> = templates.iter().map(|t| t.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["login_code", "order_update", "spring_sale"]);
}

#[tokio::test]
async fn the_token_is_stored_sealed_and_never_returned() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    let created = app.connect(ANN, META_TOKEN).await;
    let list = app.list(ANN).await;
    for raw in [&created.raw, &list.raw] {
        assert!(!raw.contains(META_TOKEN));
        assert!(!raw.contains("system_user_token"));
    }
    let rows = stored_connections(&app, &ws).await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].system_user_token.is_some());
    assert!(
        !serde_json::to_string(&rows[0])
            .unwrap()
            .contains(META_TOKEN)
    );
}

#[tokio::test]
async fn first_waba_currency_is_suggested_as_workspace_currency() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    app.connect(ANN, META_TOKEN).await;

    let events = app.bus.published_of(event_types::CURRENCY_SUGGESTED);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].workspace_id.as_deref(), Some(ws.as_str()));
    let s: CurrencySuggested = events[0].decode().unwrap();
    assert_eq!(s.workspace_id, ws);
    assert_eq!(s.currency, "EUR");
    assert_eq!(s.suggested_at, common::connections::T0);
}

#[tokio::test]
async fn token_is_validated_before_anything_is_saved() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    app.meta
        .add_token("EAAFakeExpiredToken000000", FakeToken::expired());
    app.meta
        .add_token("EAAFakeNoWhatsAppScope0000", FakeToken::no_whatsapp_scope());

    for (token, code) in [
        ("EAAFakeUnknownToken000000", "token_invalid"),
        ("EAAFakeExpiredToken000000", "token_invalid"),
        ("short", "token_invalid"),
        ("EAAFake token with spaces", "token_invalid"),
        ("EAAFakeNoWhatsAppScope0000", "token_missing_scope"),
    ] {
        let res = app.connect(ANN, token).await;
        assert_eq!(res.status, 422, "{token}: {}", res.raw);
        assert_eq!(res.body["code"], code, "{token}");
    }
    assert!(stored_connections(&app, &ws).await.is_empty());
    assert!(app.bus.published().is_empty());
}

#[tokio::test]
async fn token_without_listed_wabas_needs_a_waba_id() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    let token = "EAAFakeAllAssetsToken0000";
    app.meta
        .add_token(token, FakeToken::read_only(&[]).without_targets());

    let res = app.connect(ANN, token).await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body["code"], "waba_id_required");

    let body = json!({ "system_user_token": token, "waba_id": WABA_2 });
    let res = app
        .call("POST", "/connections", Some(ANN), Some(body))
        .await;
    assert_eq!(res.status, 201, "{}", res.raw);
    assert_eq!(res.body["connection"]["wabas"][0]["id"], WABA_2);
}

#[tokio::test]
async fn a_waba_the_token_cannot_read_is_rejected() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    for waba_id in [WABA_2, "9999", "../me", "1001?fields=x"] {
        let body = json!({ "system_user_token": META_TOKEN, "waba_id": waba_id });
        let res = app
            .call("POST", "/connections", Some(ANN), Some(body))
            .await;
        assert_eq!(res.status, 422, "{waba_id}");
        assert_eq!(res.body["code"], "waba_not_accessible", "{waba_id}");
    }
}

#[tokio::test]
async fn a_waba_connected_to_another_workspace_is_rejected() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    let ben_ws = app.workspace_of(BEN).await;
    assert_eq!(app.connect(ANN, META_TOKEN).await.status, 201);

    // Ben's token covers WABA 1001 (Ann's) and 1002: all or nothing.
    let res = app.connect(BEN, BEN_META_TOKEN).await;
    assert_eq!(res.status, 409);
    assert_eq!(res.body["code"], "waba_already_connected");
    assert!(stored_connections(&app, &ben_ws).await.is_empty());
    let claim = app
        .db
        .table::<WabaClaimRow>()
        .get(&WabaClaimRow::key_of(WABA_2))
        .await
        .unwrap();
    assert!(claim.is_none(), "no partial claim left behind");

    // The same WABA twice in one Workspace.
    let res = app.connect(ANN, META_TOKEN_2).await;
    assert_eq!(res.status, 409);
    assert_eq!(res.body["code"], "waba_already_in_workspace");
}

#[tokio::test]
async fn concurrent_connects_of_one_waba_let_exactly_one_win() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    app.workspace_of(BEN).await;
    app.meta
        .add_token("EAAFakeBenOnly1001000000", FakeToken::read_only(&[WABA]));
    let (a, b) = tokio::join!(
        app.connect(ANN, META_TOKEN),
        app.connect(BEN, "EAAFakeBenOnly1001000000"),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [201, 409]);
}

#[tokio::test]
async fn a_token_that_can_send_messages_is_flagged_not_read_only() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    let token = "EAAFakeMessagingToken0000";
    app.meta
        .add_token(token, FakeToken::read_only(&[WABA]).with_messaging());
    let res = app.connect(ANN, token).await;
    assert_eq!(res.status, 201);
    assert_eq!(res.body["read_only"], false);
}

#[tokio::test]
async fn rotate_replaces_the_token_after_validating_it_against_the_wabas() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    let id = app.connect(ANN, META_TOKEN).await.body["connection"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/connections/{id}/token");

    // A token that cannot read WABA 1001 is refused; the old one stays.
    app.meta
        .add_token("EAAFakeOtherWabaToken0000", FakeToken::read_only(&[WABA_2]));
    let res = app
        .call(
            "PUT",
            &path,
            Some(ANN),
            Some(json!({ "system_user_token": "EAAFakeOtherWabaToken0000" })),
        )
        .await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body["code"], "waba_not_accessible");
    let res = app
        .call(
            "PUT",
            &path,
            Some(ANN),
            Some(json!({ "system_user_token": "EAAFakeUnknown00000000" })),
        )
        .await;
    assert_eq!(res.body["code"], "token_invalid");
    assert_eq!(
        app.list(ANN).await.body["connections"][0]["token_last4"],
        "abcd"
    );

    let res = app
        .call(
            "PUT",
            &path,
            Some(ANN),
            Some(json!({ "system_user_token": META_TOKEN_2 })),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(res.body["connection"]["token_last4"], "wxyz");
    assert_eq!(
        res.body["connection"]["token_updated_at"],
        common::connections::T0
    );
    assert!(!res.raw.contains(META_TOKEN_2));
    assert_eq!(
        app.list(ANN).await.body["connections"][0]["token_last4"],
        "wxyz"
    );
    let rows = stored_connections(&app, &ws).await;
    assert!(
        !serde_json::to_string(&rows[0])
            .unwrap()
            .contains(META_TOKEN_2)
    );

    // Another Workspace cannot touch it.
    app.workspace_of(BEN).await;
    let res = app
        .call(
            "PUT",
            &path,
            Some(BEN),
            Some(json!({ "system_user_token": BEN_META_TOKEN })),
        )
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "connection_not_found");
}

#[tokio::test]
async fn remove_deletes_the_connection_and_frees_its_wabas() {
    let app = ConnectionsApp::new().await;
    let ws = app.workspace_of(ANN).await;
    app.workspace_of(BEN).await;
    let id = app.connect(ANN, META_TOKEN).await.body["connection"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/connections/{id}");

    let res = app.call("DELETE", &path, Some(BEN), None).await;
    assert_eq!(res.status, 404, "only its own Workspace removes it");

    let res = app.call("DELETE", &path, Some(ANN), None).await;
    assert_eq!(res.status, 204);
    assert_eq!(app.list(ANN).await.body["connections"], json!([]));
    assert!(stored_connections(&app, &ws).await.is_empty());
    let templates = app
        .db
        .table::<WabaTemplateRow>()
        .query(Query::partition(WABA))
        .await
        .unwrap()
        .items;
    assert!(templates.is_empty());

    // The WABA is free for another Workspace now.
    assert_eq!(app.connect(BEN, BEN_META_TOKEN).await.status, 201);
    assert_eq!(app.call("DELETE", &path, Some(ANN), None).await.status, 404);
}

#[tokio::test]
async fn meta_throttling_is_retried_then_reported() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;

    // Short throttling: retried with backoff, the user sees nothing.
    app.meta.throttle_next(1, 80008, None);
    assert_eq!(app.connect(ANN, META_TOKEN).await.status, 201);

    // Meta asks for minutes: no wait in a request, 503 with Retry-After.
    let ben = app.workspace_of(BEN).await;
    app.meta
        .add_token("EAAFakeBenOnly1002000000", FakeToken::read_only(&[WABA_2]));
    app.meta.throttle_next(1, 80008, Some(2));
    let res = app.connect(BEN, "EAAFakeBenOnly1002000000").await;
    assert_eq!(res.status, 503);
    assert_eq!(res.body["code"], "meta_rate_limited");
    assert_eq!(res.retry_after.as_deref(), Some("120"));
    assert!(stored_connections(&app, &ben).await.is_empty());

    app.meta.fail_next(10, 500);
    let res = app.connect(BEN, "EAAFakeBenOnly1002000000").await;
    assert_eq!(res.status, 502);
    assert_eq!(res.body["code"], "meta_unavailable");
}

#[tokio::test]
async fn routes_need_a_signed_in_owner_with_a_workspace() {
    let app = ConnectionsApp::new().await;
    let res = app.call("GET", "/connections", None, None).await;
    assert_eq!(res.status, 401);
    let res = app.list(NEWBIE).await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body["code"], "workspace_required");
    let res = app
        .call(
            "POST",
            "/connections",
            Some(ANN),
            Some(json!({ "token": "x" })),
        )
        .await;
    assert_eq!(res.status, 400, "unknown fields are refused");
}

#[tokio::test]
async fn webhooks_to_a_polling_connection_are_unknown() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    let id = app.connect(ANN, META_TOKEN).await.body["connection"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            "POST",
            &format!("/webhooks/meta/{id}"),
            None,
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, 404);
}
