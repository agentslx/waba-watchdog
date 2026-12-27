//! Seam 1: feature flags gate Lint (`lint_rules`) and AI Lint (`ai_lint`)
//! after auth and before any Entitlement is counted. Uses the real product
//! catalog: rule Lint on, AI Lint off by default.

mod common;

use common::{CUSTOMER, app_with_flags, entitlements_with_ai, lint_body, llm, product_flags};
use serde_json::{Value, json};
use shared_entities::entitlements::Limit;
use shared_entities::flag_catalog::{AI_LINT, LINT_RULES};
use shared_entities::lint::event_types;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DRAFT: &str = "Hi {{1}}, your order has shipped. Don't miss our new collection!";

fn ai_body() -> Value {
    let mut b = lint_body("en", DRAFT, json!({"1": "Ana"}));
    b["ai"] = json!(true);
    b
}

fn chat(content: &str) -> Value {
    json!({
        "id": "chatcmpl-fake", "object": "chat.completion", "created": 1, "model": "fake-cheap-model",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 10, "total_tokens": 20}
    })
}

async fn model() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(chat(&json!({"findings": []}).to_string())),
        )
        .mount(&server)
        .await;
    server
}

/// The product catalog, a model, a Plan with 20 AI Lints.
async fn setup(run_jobs: bool) -> (common::TestApp, MockServer, String) {
    let server = model().await;
    let app = app_with_flags(
        Some(llm(&format!("{}/v1", server.uri()))),
        run_jobs,
        product_flags(),
    );
    let ws = app.sign_up().await;
    app.entitlements_changed(
        &ws,
        entitlements_with_ai(true, Limit::Count(20)),
        common::T0 - 10,
    )
    .await;
    (app, server, ws)
}

#[tokio::test]
async fn ai_lint_is_off_by_default_and_never_counted_or_called() {
    let (app, server, _) = setup(true).await;

    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.status, 200);
    assert_eq!(info.body["ai"]["available"], false);

    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["ai"]["state"], "disabled");
    assert!(res.body["ai"].get("review_id").is_none());
    assert_eq!(res.body["ai"]["usage"]["used"], 0, "not counted");
    assert_eq!(res.body["usage"]["used"], 1, "the rule Lint still runs");
    assert!(!res.body["findings"].as_array().unwrap().is_empty());
    assert!(app.bus.published_of(event_types::AI_LINT_USAGE).is_empty());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn ai_lint_turned_on_for_one_workspace_runs() {
    let (app, server, ws) = setup(true).await;
    app.set_flag(AI_LINT, Some(&ws), Some(true)).await;

    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["ai"]["available"], true);
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.body["ai"]["state"], "pending");
    assert_eq!(res.body["ai"]["usage"]["used"], 1);
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_queued_review_fails_without_the_model_once_ai_lint_is_switched_off() {
    let (app, server, ws) = setup(false).await;
    app.set_flag(AI_LINT, None, Some(true)).await;
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    let id = res.body["ai"]["review_id"].as_str().unwrap().to_owned();

    app.set_flag(AI_LINT, Some(&ws), Some(false)).await;
    app.deliver_jobs().await;

    let review = app
        .get(&format!("/templates/lint/reviews/{id}"), Some(CUSTOMER))
        .await;
    assert_eq!(review.body["state"], "failed", "{}", review.body);
    assert_eq!(review.body["usage"]["used"], 0, "given back");
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn lint_rules_off_refuses_lint_before_counting() {
    let (app, _server, ws) = setup(true).await;
    app.set_flag(LINT_RULES, Some(&ws), Some(false)).await;

    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body, json!({"code": "feature_disabled"}));
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.status, 403);
    assert_eq!(info.body["code"], "feature_disabled");
    let review = app.get("/templates/lint/reviews/any", Some(CUSTOMER)).await;
    assert_eq!(review.status, 403);

    // Back on (override cleared): nothing was counted meanwhile.
    app.set_flag(LINT_RULES, Some(&ws), None).await;
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.status, 200);
    assert_eq!(info.body["usage"]["used"], 0);
}

#[tokio::test]
async fn lint_rules_off_globally_still_needs_auth_first() {
    let (app, _server, _) = setup(true).await;
    app.set_flag(LINT_RULES, None, Some(false)).await;
    assert_eq!(app.get("/templates/lint", None).await.status, 401);
    assert_eq!(app.get("/templates/lint", Some(CUSTOMER)).await.status, 403);
}
