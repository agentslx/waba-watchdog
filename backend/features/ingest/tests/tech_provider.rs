//! Seam 1: Tech Provider Data Mode (Meta Embedded Signup), against the fake
//! Meta server. The app sends the signup's authorization code with the WABA
//! id from Meta's session info; we exchange the code for a business token
//! (product App ID + App Secret), store it sealed, claim and discover the
//! WABA, and subscribe the product's app to it. Webhooks of the product's
//! own Meta app arrive on one URL and are routed to the right Workspace by
//! WABA id. Flag `tech_provider` (default off) gates the connect routes.

mod common;

use common::connections::{
    ANN, BEN, BEN_META_TOKEN, ConnectionsApp, META_APP_ID, META_APP_SECRET, PRODUCT_APP_ID,
    PRODUCT_APP_SECRET, PRODUCT_VERIFY_TOKEN, Res, WABA, WABA_2,
};
use infra_meta_graph::fake::FakeToken;
use infra_runtime::App;
use infra_runtime::testing::{invoke_lambda, schedule_event};
use ingest::data::datasources::db_datasource::{
    MetaAppConnectionRow, WabaClaimRow, connection_key,
};
use serde_json::{Value, json};
use shared_entities::flag_catalog::TECH_PROVIDER;
use shared_entities::observation::{TemplateCategoryUpdate, TemplateState, event_types};
use shared_entities::regional_band::{self, BandCountries};

/// Fake business integration system user tokens (test only).
const ANN_BUSINESS_TOKEN: &str = "EAAFakeBusinessTokenAnn0001abcd";
const BEN_BUSINESS_TOKEN: &str = "EAAFakeBusinessTokenBen0001wxyz";

/// Meta's signup gives the code to the browser; the fake issues it to the
/// product app for the business token.
fn issue_code(app: &ConnectionsApp, code: &str, token: &str, wabas: &[&str]) {
    app.meta.add_token(
        token,
        FakeToken::read_only(wabas)
            .with_messaging()
            .for_app(PRODUCT_APP_ID),
    );
    app.meta.add_signup_code(code, PRODUCT_APP_ID, token);
}

async fn enable_flag(app: &ConnectionsApp) {
    app.set_flag(TECH_PROVIDER, None, Some(true)).await;
}

async fn signup(app: &ConnectionsApp, user: &str, code: &str, waba: &str) -> Res {
    app.call(
        "POST",
        "/connections/tech-provider",
        Some(user),
        Some(json!({ "code": code, "waba_id": waba, "phone_number_id": "2001" })),
    )
    .await
}

/// Ann connects WABA 1001 through Embedded Signup; returns the connection id.
async fn ann_connected(app: &ConnectionsApp) -> String {
    app.workspace_of(ANN).await;
    enable_flag(app).await;
    issue_code(app, "code-ann", ANN_BUSINESS_TOKEN, &[WABA]);
    let res = signup(app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    res.body["connection"]["id"].as_str().unwrap().to_owned()
}

/// A Template Category update for `waba` (one Observation).
fn category_entry(waba: &str, template_id: u64) -> Value {
    json!({
        "id": waba,
        "time": 1_782_460_800,
        "changes": [{
            "field": "template_category_update",
            "value": {
                "message_template_id": template_id,
                "message_template_name": "order_update",
                "message_template_language": "en_US",
                "previous_category": "UTILITY",
                "new_category": "MARKETING"
            }
        }]
    })
}

fn body(entries: Vec<Value>) -> String {
    json!({ "object": "whatsapp_business_account", "entry": entries }).to_string()
}

#[tokio::test]
async fn tech_provider_is_off_by_default() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    issue_code(&app, "code-ann", ANN_BUSINESS_TOKEN, &[WABA]);

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 403, "{}", res.raw);
    assert_eq!(res.body["code"], "feature_disabled");
    // Refused before any Meta call: the code is still unused.
    assert!(app.meta.requests().is_empty());
}

#[tokio::test]
async fn embedded_signup_exchanges_the_code_and_connects_the_waba() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    enable_flag(&app).await;
    issue_code(&app, "code-ann", ANN_BUSINESS_TOKEN, &[WABA]);

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let connection = &res.body["connection"];
    assert_eq!(connection["data_mode"], "tech_provider");
    // The business token never leaves the backend, not even its last 4.
    assert!(connection["token_last4"].is_null());
    assert!(!res.raw.contains(ANN_BUSINESS_TOKEN));
    assert!(!res.raw.contains("abcd"));
    assert!(connection["webhook"].is_null());
    let waba = &connection["wabas"][0];
    assert_eq!(waba["id"], WABA);
    assert_eq!(waba["currency"], "EUR");
    assert_eq!(waba["phone_numbers"].as_array().unwrap().len(), 2);
    assert_eq!(waba["template_count"], 3);
    // Same health rules as Webhook mode: push data expected.
    assert_eq!(waba["health"]["state"], "awaiting_first_event");
    assert_eq!(waba["health"]["subscription"]["status"], "subscribed");

    // The product's app is subscribed to the WABA's webhooks.
    assert_eq!(
        app.meta.subscribed_apps(WABA),
        vec![PRODUCT_APP_ID.to_owned()]
    );
    assert_eq!(app.meta.requests()[0], "oauth/access_token");

    // Stored sealed, under the Workspace's claim of the WABA.
    let id = connection["id"].as_str().unwrap();
    let row = app
        .db
        .table::<MetaAppConnectionRow>()
        .get(&connection_key(id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.data_mode, "tech_provider");
    assert_eq!(row.app_id.as_deref(), Some(PRODUCT_APP_ID));
    assert!(row.app_secret.is_none());
    let sealed = serde_json::to_string(&row.system_user_token).unwrap();
    assert!(!sealed.contains(ANN_BUSINESS_TOKEN));
    let claim = app
        .db
        .table::<WabaClaimRow>()
        .get(&WabaClaimRow::key_of(WABA))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claim.connection_id, id);

    // The list shows it the same way; the WABA currency is suggested.
    let list = app.list(ANN).await;
    assert_eq!(list.body["connections"][0]["data_mode"], "tech_provider");
    assert!(!list.raw.contains(ANN_BUSINESS_TOKEN));
    assert_eq!(
        app.bus.published_of("workspace.currency_suggested").len(),
        1
    );
}

#[tokio::test]
async fn a_tech_provider_waba_reports_band_countries_and_is_polled_for_templates() {
    let app = ConnectionsApp::new().await;
    let connection_id = ann_connected(&app).await;
    let ws = app.workspace_of(ANN).await;

    // Regional Band: the new numbers' countries go to `billing`.
    let reported: Vec<BandCountries> = app
        .bus
        .published_of(regional_band::event_types::BAND_COUNTRIES)
        .iter()
        .map(|e| e.decode().unwrap())
        .collect();
    assert_eq!(reported.len(), 1);
    assert_eq!(reported[0].workspace_id, ws);
    assert_eq!(reported[0].phone_numbers, 2);

    // The discovered Templates are `templates`' first state.
    let states = || {
        app.bus
            .published_of(event_types::TEMPLATE_STATE)
            .iter()
            .map(|e| e.decode::<TemplateState>().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(states().len(), 3);

    // The scheduled Template poll reads the Tech Provider WABA too.
    app.meta
        .update_template(WABA, "3001", json!({"correct_category": "MARKETING"}));
    app.clock.advance(86_400);
    let lambda = App::new("ingest", app.app()).on_schedule(ingest::jobs(&app.infra));
    invoke_lambda(&lambda, schedule_event("poll-templates"))
        .await
        .expect("job runs");
    let all = states();
    assert_eq!(all.len(), 4);
    assert_eq!(all[3].template.template_id, "3001");
    assert_eq!(all[3].correct_category.as_deref(), Some("MARKETING"));
    assert!(!connection_id.is_empty());
}

#[tokio::test]
async fn a_used_or_unknown_code_is_refused() {
    let app = ConnectionsApp::new().await;
    ann_connected(&app).await;

    // The code was used by the first signup.
    let res = signup(&app, ANN, "code-ann", WABA_2).await;
    assert_eq!(res.status, 422, "{}", res.raw);
    assert_eq!(res.body["code"], "signup_code_invalid");

    let res = signup(&app, ANN, "", WABA_2).await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body["code"], "signup_code_invalid");
}

#[tokio::test]
async fn a_waba_outside_the_business_token_is_refused_and_not_claimed() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    enable_flag(&app).await;
    // Session info names 1002, but the token was granted 1001 only.
    issue_code(&app, "code-ann", ANN_BUSINESS_TOKEN, &[WABA]);

    let res = signup(&app, ANN, "code-ann", WABA_2).await;
    assert_eq!(res.status, 422, "{}", res.raw);
    assert_eq!(res.body["code"], "waba_not_accessible");
    let claim = app
        .db
        .table::<WabaClaimRow>()
        .get(&WabaClaimRow::key_of(WABA_2))
        .await
        .unwrap();
    assert!(claim.is_none());

    let res = signup(&app, ANN, "code-x", "not-a-waba").await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body["code"], "waba_not_accessible");
}

#[tokio::test]
async fn a_token_of_another_app_is_refused() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    enable_flag(&app).await;
    // A code for the product app that yields a token of another app.
    app.meta.add_token(
        ANN_BUSINESS_TOKEN,
        FakeToken::read_only(&[WABA]).for_app(META_APP_ID),
    );
    app.meta
        .add_signup_code("code-ann", PRODUCT_APP_ID, ANN_BUSINESS_TOKEN);

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 422, "{}", res.raw);
    assert_eq!(res.body["code"], "token_invalid");
}

#[tokio::test]
async fn a_waba_held_by_another_workspace_is_refused() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(BEN).await;
    assert_eq!(app.connect(BEN, BEN_META_TOKEN).await.status, 201);
    app.workspace_of(ANN).await;
    enable_flag(&app).await;
    issue_code(&app, "code-ann", ANN_BUSINESS_TOKEN, &[WABA]);

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 409, "{}", res.raw);
    assert_eq!(res.body["code"], "waba_already_connected");
}

#[tokio::test]
async fn without_the_product_app_configured_signup_is_unavailable() {
    let mut app = ConnectionsApp::new().await;
    app.infra.tech_provider = None;
    app.workspace_of(ANN).await;
    enable_flag(&app).await;

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 503, "{}", res.raw);
    assert_eq!(res.body["code"], "tech_provider_unavailable");
}

#[tokio::test]
async fn token_and_webhook_routes_refuse_a_tech_provider_connection() {
    let app = ConnectionsApp::new().await;
    let id = ann_connected(&app).await;

    let res = app
        .call(
            "PUT",
            &format!("/connections/{id}/token"),
            Some(ANN),
            Some(json!({ "system_user_token": "EAAFakeSystemUserTokenAnn0001abcd" })),
        )
        .await;
    assert_eq!(res.status, 409, "{}", res.raw);
    assert_eq!(res.body["code"], "tech_provider_connection");

    let res = app
        .call(
            "PUT",
            &format!("/connections/{id}/webhook"),
            Some(ANN),
            Some(json!({ "app_id": META_APP_ID, "app_secret": META_APP_SECRET })),
        )
        .await;
    assert_eq!(res.status, 409, "{}", res.raw);
    assert_eq!(res.body["code"], "tech_provider_connection");
}

#[tokio::test]
async fn subscription_failure_is_shown_and_can_be_retried() {
    let app = ConnectionsApp::new().await;
    app.workspace_of(ANN).await;
    enable_flag(&app).await;
    app.meta.add_token(
        ANN_BUSINESS_TOKEN,
        FakeToken::read_only(&[WABA])
            .for_app(PRODUCT_APP_ID)
            .cannot_subscribe(),
    );
    app.meta
        .add_signup_code("code-ann", PRODUCT_APP_ID, ANN_BUSINESS_TOKEN);

    let res = signup(&app, ANN, "code-ann", WABA).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let id = res.body["connection"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"]["status"],
        "not_permitted"
    );

    let res = app
        .call(
            "POST",
            &format!("/connections/{id}/tech-provider/subscribe"),
            Some(ANN),
            None,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.raw);
    assert_eq!(
        res.body["connection"]["wabas"][0]["health"]["subscription"]["status"],
        "not_permitted"
    );
    let tries = app
        .meta
        .requests()
        .iter()
        .filter(|r| *r == &format!("POST {WABA}/subscribed_apps"))
        .count();
    assert_eq!(tries, 2);
}

#[tokio::test]
async fn app_webhooks_are_routed_to_the_workspace_holding_the_waba() {
    let app = ConnectionsApp::new().await;
    let ann_connection = ann_connected(&app).await;
    let ann_ws = app.workspace_of(ANN).await;
    let ben_ws = app.workspace_of(BEN).await;
    issue_code(&app, "code-ben", BEN_BUSINESS_TOKEN, &[WABA_2]);
    let res = signup(&app, BEN, "code-ben", WABA_2).await;
    assert_eq!(res.status, 201, "{}", res.raw);
    let ben_connection = res.body["connection"]["id"].as_str().unwrap().to_owned();

    // One delivery of the product's app: Ann's WABA, Ben's WABA, and one
    // nobody connected (dropped).
    let payload = body(vec![
        category_entry(WABA, 7001),
        category_entry(WABA_2, 7002),
        category_entry("1999", 7003),
    ]);
    assert_eq!(
        app.post_app_webhook(&payload, PRODUCT_APP_SECRET).await,
        200
    );

    let updates = app.bus.published_of(event_types::TEMPLATE_CATEGORY_UPDATE);
    assert_eq!(updates.len(), 2);
    let routed: Vec<(String, String, String)> = updates
        .iter()
        .map(|e| {
            let u: TemplateCategoryUpdate = e.decode().unwrap();
            (
                e.workspace_id.clone().unwrap(),
                e.connection_id.clone().unwrap(),
                u.template.template_id,
            )
        })
        .collect();
    assert!(routed.contains(&(ann_ws, ann_connection, "7001".into())));
    assert!(routed.contains(&(ben_ws, ben_connection, "7002".into())));

    // Health: the first event arrived.
    let list = app.list(ANN).await;
    let health = &list.body["connections"][0]["wabas"][0]["health"];
    assert_eq!(health["state"], "healthy", "{}", list.raw);
    assert!(health["last_event_at"].is_i64());

    // Meta's retry of the same delivery publishes nothing new.
    assert_eq!(
        app.post_app_webhook(&payload, PRODUCT_APP_SECRET).await,
        200
    );
    assert_eq!(
        app.bus
            .published_of(event_types::TEMPLATE_CATEGORY_UPDATE)
            .len(),
        2
    );
}

#[tokio::test]
async fn app_webhooks_need_the_product_app_signature() {
    let app = ConnectionsApp::new().await;
    ann_connected(&app).await;
    let payload = body(vec![category_entry(WABA, 7001)]);

    assert_eq!(app.post_app_webhook(&payload, "wrong-secret").await, 401);
    assert_eq!(app.post_app_webhook(&payload, META_APP_SECRET).await, 401);
    assert!(
        app.bus
            .published_of(event_types::TEMPLATE_CATEGORY_UPDATE)
            .is_empty()
    );
    // The per-connection URL does not accept a Tech Provider connection.
    let list = app.list(ANN).await;
    let id = list.body["connections"][0]["id"].as_str().unwrap();
    assert_eq!(
        app.post_webhook(id, &payload, PRODUCT_APP_SECRET).await,
        404
    );
}

#[tokio::test]
async fn app_webhook_delivery_is_not_gated_by_the_flag() {
    let app = ConnectionsApp::new().await;
    ann_connected(&app).await;
    app.set_flag(TECH_PROVIDER, None, Some(false)).await;

    let payload = body(vec![category_entry(WABA, 7001)]);
    assert_eq!(
        app.post_app_webhook(&payload, PRODUCT_APP_SECRET).await,
        200
    );
    assert_eq!(
        app.bus
            .published_of(event_types::TEMPLATE_CATEGORY_UPDATE)
            .len(),
        1
    );
}

#[tokio::test]
async fn app_webhook_verification_uses_the_product_verify_token() {
    let app = ConnectionsApp::new().await;
    let verify = |token: &str| {
        format!(
            "/webhooks/meta/tech-provider?hub.mode=subscribe&hub.verify_token={token}&hub.challenge=42"
        )
    };

    let res = app
        .call("GET", &verify(PRODUCT_VERIFY_TOKEN), None, None)
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.raw, "42");
    let res = app.call("GET", &verify("wrong"), None, None).await;
    assert_eq!(res.status, 403);

    let mut app = app;
    app.infra.tech_provider = None;
    let res = app
        .call("GET", &verify(PRODUCT_VERIFY_TOKEN), None, None)
        .await;
    assert_eq!(res.status, 404);
}

#[tokio::test]
async fn removing_a_tech_provider_connection_frees_the_waba_and_drops_its_webhooks() {
    let app = ConnectionsApp::new().await;
    let id = ann_connected(&app).await;

    let res = app
        .call("DELETE", &format!("/connections/{id}"), Some(ANN), None)
        .await;
    assert_eq!(res.status, 204, "{}", res.raw);
    let row = app
        .db
        .table::<MetaAppConnectionRow>()
        .get(&connection_key(&id))
        .await
        .unwrap();
    assert!(row.is_none());
    let claim = app
        .db
        .table::<WabaClaimRow>()
        .get(&WabaClaimRow::key_of(WABA))
        .await
        .unwrap();
    assert!(claim.is_none());

    let payload = body(vec![category_entry(WABA, 7001)]);
    assert_eq!(
        app.post_app_webhook(&payload, PRODUCT_APP_SECRET).await,
        200
    );
    assert!(
        app.bus
            .published_of(event_types::TEMPLATE_CATEGORY_UPDATE)
            .is_empty()
    );
}
