//! Seam 1: `workspace.currency_suggested` (e.g. the first WABA's Meta
//! currency, from `ingest`) replaces only the initial default currency.

mod common;

use common::{ANN, TestApp, app};
use infra_event_bus::Envelope;
use serde_json::json;
use shared_entities::workspace::{CurrencySuggested, VERSION, event_types};

async fn suggest(app: &TestApp, workspace_id: &str, currency: &str) {
    let payload = CurrencySuggested {
        workspace_id: workspace_id.to_owned(),
        currency: currency.to_owned(),
        suggested_at: common::T0,
    };
    let envelope = Envelope::new(
        event_types::CURRENCY_SUGGESTED,
        VERSION,
        common::T0,
        &payload,
    )
    .unwrap()
    .with_id(format!(
        "workspace.currency_suggested:{workspace_id}:{currency}"
    ))
    .workspace(workspace_id);
    app.events.handle(envelope).await.unwrap();
}

async fn workspace_id(app: &TestApp) -> String {
    app.get("/workspace", Some(ANN)).await.body["workspace"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn first_suggestion_replaces_the_default_currency() {
    let app = app();
    let ws = workspace_id(&app).await;
    suggest(&app, &ws, "eur").await;
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["currency"],
        "EUR"
    );

    // A later suggestion (second WABA) does not change it again; redelivery is a no-op.
    suggest(&app, &ws, "BRL").await;
    suggest(&app, &ws, "EUR").await;
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["currency"],
        "EUR"
    );
}

#[tokio::test]
async fn a_currency_the_user_chose_is_kept() {
    let app = app();
    let ws = workspace_id(&app).await;
    app.patch("/workspace", Some(ANN), json!({ "currency": "VND" }))
        .await;
    suggest(&app, &ws, "EUR").await;
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["currency"],
        "VND"
    );
}

#[tokio::test]
async fn the_user_can_still_change_a_suggested_currency() {
    let app = app();
    let ws = workspace_id(&app).await;
    suggest(&app, &ws, "EUR").await;
    let res = app
        .patch("/workspace", Some(ANN), json!({ "currency": "USD" }))
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["workspace"]["currency"], "USD");
}

#[tokio::test]
async fn unknown_codes_and_other_event_types_are_ignored() {
    let app = app();
    let ws = workspace_id(&app).await;
    suggest(&app, &ws, "XYZ").await;
    let other = Envelope::new("something.else", 1, common::T0, &json!({})).unwrap();
    app.events.handle(other).await.unwrap();
    assert_eq!(
        app.get("/workspace", Some(ANN)).await.body["workspace"]["currency"],
        "USD"
    );
}
