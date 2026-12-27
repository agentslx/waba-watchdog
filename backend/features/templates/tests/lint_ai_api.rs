//! Seam 1: AI Lint (`POST /templates/lint` with `ai: true`, `GET
//! /templates/lint/reviews/{id}`) against a scripted fake OpenAI-compatible
//! server (wiremock, no real network): async job, strict output, merge with
//! the rule findings, monthly AI Lint Entitlement, graceful degrade.

mod common;

use std::time::Duration;

use common::{CUSTOMER, app, app_with, entitlements_with_ai, lint_body, llm};
use infra_db::Key;
use serde_json::{Value, json};
use shared_entities::entitlements::Limit;
use shared_entities::lint::{AiLintUsage, event_types};
use templates::data::datasources::db_datasource::LintReviewRow;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DRAFT: &str = "Hi {{1}}, your order has shipped. Don't miss our new collection!";

fn chat(content: &str) -> Value {
    json!({
        "id": "chatcmpl-fake", "object": "chat.completion", "created": 1, "model": "fake-cheap-model",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 10, "total_tokens": 20}
    })
}

fn answer() -> String {
    json!({"findings": [
        {"part": "body", "index": null, "variable": null, "text": "Don't miss our new collection",
         "start": 35, "signal": "promotion", "severity": "high",
         "rewrite": "Hi {{1}}, your order has shipped.", "note": "Promotes products in an order update."},
        {"part": "body", "index": null, "variable": null, "text": "Free gift inside",
         "start": 0, "signal": "promotion", "severity": "high", "rewrite": "x", "note": null}
    ]})
    .to_string()
}

async fn model(response: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(response)
        .mount(&server)
        .await;
    server
}

fn ai_body() -> Value {
    let mut b = lint_body("en", DRAFT, json!({"1": "Ana"}));
    b["ai"] = json!(true);
    b
}

async fn on_plan(app: &common::TestApp, ai: Limit) -> String {
    let ws = app.sign_up().await;
    app.entitlements_changed(&ws, entitlements_with_ai(true, ai), common::T0 - 10)
        .await;
    ws
}

fn usage_events(app: &common::TestApp) -> Vec<i64> {
    app.bus
        .published_of(event_types::AI_LINT_USAGE)
        .iter()
        .map(|e| e.decode::<AiLintUsage>().unwrap().delta)
        .collect()
}

#[tokio::test]
async fn without_a_model_ai_lint_is_unavailable_and_rules_still_run() {
    let app = app();
    on_plan(&app, Limit::Count(20)).await;
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["ai"]["available"], false);
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["ai"]["state"], "unavailable");
    assert!(res.body["ai"].get("review_id").is_none());
    assert_eq!(res.body["ai"]["usage"]["used"], 0);
    assert_eq!(res.body["usage"]["used"], 1, "the rule Lint counted");
    assert!(app.bus.published().is_empty());
}

#[tokio::test]
async fn free_has_no_ai_lints() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat(&answer()))).await;
    let app = app_with(Some(llm(&format!("{}/v1", server.uri()))), true);
    app.sign_up().await;
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["ai"]["available"], true);
    assert_eq!(info.body["ai"]["usage"]["limit"], Value::Null);
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["ai"]["state"], "not_in_plan");
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_ai_review_runs_as_a_job_and_merges_with_the_rule_findings() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer fake-llm-key"))
        .and(body_partial_json(json!({
            "model": "fake-cheap-model",
            "temperature": 0.0,
            "response_format": {"type": "json_schema", "json_schema": {"name": "lint_review", "strict": true}}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat(&answer())))
        .expect(1)
        .mount(&server)
        .await;
    let app = app_with(Some(llm(&format!("{}/v1", server.uri()))), true);
    let ws = on_plan(&app, Limit::Count(20)).await;

    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(res.status, 200, "{}", res.body);
    let ai = &res.body["ai"];
    assert_eq!(ai["state"], "pending");
    assert_eq!(ai["usage"]["used"], 1);
    assert_eq!(ai["usage"]["limit"], 20);
    assert_eq!(ai["usage"]["remaining"], 19);
    let id = ai["review_id"].as_str().unwrap().to_owned();
    assert!(
        res.body["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["source"] == "rules")
    );

    let review = app
        .get(&format!("/templates/lint/reviews/{id}"), Some(CUSTOMER))
        .await;
    assert_eq!(review.status, 200, "{}", review.body);
    assert_eq!(review.body["state"], "done");
    assert_eq!(review.body["failure"], Value::Null);
    let report = &review.body["report"];
    assert_eq!(report["verdict"], "likely_marketing");
    let llm: Vec<&Value> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["source"] == "llm")
        .collect();
    assert_eq!(llm.len(), 1, "the phrase not in the draft is dropped");
    assert_eq!(llm[0]["text"], "Don't miss our new collection");
    assert_eq!(
        llm[0]["location"],
        json!({"part": "body", "start": 34, "end": 63})
    );
    assert_eq!(llm[0]["rule_id"], Value::Null);
    assert_eq!(review.body["usage"]["used"], 1);

    // The prompt carries the draft as data in the user message.
    let sent: Value =
        serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();
    let user = sent["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "user")
        .unwrap();
    let text = user["content"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| user["content"].to_string());
    assert!(text.contains("your order has shipped"), "{text}");

    // The draft is not kept once the review finished.
    let row = app
        .db
        .table::<LintReviewRow>()
        .get(&Key::new(&ws, &id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.review.draft, None);

    // A redelivered job does not call the model again (`expect(1)`).
    app.deliver_jobs().await;
    assert_eq!(usage_events(&app), vec![1], "billing hears of the AI Lint");
}

#[tokio::test]
async fn the_monthly_ai_lint_limit_refuses_without_failing_the_rule_lint() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat(&answer()))).await;
    let app = app_with(Some(llm(&format!("{}/v1", server.uri()))), true);
    on_plan(&app, Limit::Count(1)).await;
    let first = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(first.body["ai"]["state"], "pending");
    let second = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    assert_eq!(second.status, 200);
    assert_eq!(second.body["ai"]["state"], "limit_reached");
    assert_eq!(second.body["ai"]["usage"]["used"], 1);
    assert_eq!(second.body["ai"]["usage"]["remaining"], 0);
    assert!(!second.body["findings"].as_array().unwrap().is_empty());
    let off = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("en", DRAFT, json!({})),
        )
        .await;
    assert_eq!(off.body["ai"]["state"], "off");
}

async fn failed_review(response: ResponseTemplate) -> (common::TestApp, Value) {
    let server = model(response).await;
    let app = app_with(Some(llm(&format!("{}/v1", server.uri()))), true);
    on_plan(&app, Limit::Count(5)).await;
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    let id = res.body["ai"]["review_id"].as_str().unwrap().to_owned();
    let review = app
        .get(&format!("/templates/lint/reviews/{id}"), Some(CUSTOMER))
        .await;
    assert_eq!(review.status, 200);
    (app, review.body)
}

#[tokio::test]
async fn invalid_model_output_fails_the_review_and_gives_the_ai_lint_back() {
    let (app, review) = failed_review(
        ResponseTemplate::new(200).set_body_json(chat("Looks fine to me, nothing to flag.")),
    )
    .await;
    assert_eq!(review["state"], "failed");
    assert_eq!(review["failure"], "invalid_output");
    assert_eq!(review["report"], Value::Null);
    assert_eq!(review["usage"]["used"], 0);
    assert_eq!(usage_events(&app), vec![1, -1]);
}

#[tokio::test]
async fn a_provider_error_fails_the_review() {
    let (_, review) = failed_review(
        ResponseTemplate::new(500).set_body_json(json!({"error": {"message": "overloaded"}})),
    )
    .await;
    assert_eq!(review["state"], "failed");
    assert_eq!(review["failure"], "provider_error");
    assert_eq!(review["usage"]["used"], 0);
}

#[tokio::test]
async fn a_slow_model_times_out() {
    let (_, review) = failed_review(
        ResponseTemplate::new(200)
            .set_body_json(chat(&answer()))
            .set_delay(Duration::from_secs(4)),
    )
    .await;
    assert_eq!(review["state"], "failed");
    assert_eq!(review["failure"], "timed_out");
}

#[tokio::test]
async fn a_job_that_never_ran_is_failed_after_the_deadline_and_a_late_run_does_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat(&answer())))
        .expect(0)
        .mount(&server)
        .await;
    let app = app_with(Some(llm(&format!("{}/v1", server.uri()))), false);
    on_plan(&app, Limit::Count(5)).await;
    let res = app.post("/templates/lint", Some(CUSTOMER), ai_body()).await;
    let id = res.body["ai"]["review_id"].as_str().unwrap().to_owned();
    let url = format!("/templates/lint/reviews/{id}");

    let review = app.get(&url, Some(CUSTOMER)).await;
    assert_eq!(review.body["state"], "pending");
    assert_eq!(review.body["usage"]["used"], 1);

    app.clock.advance(121);
    let review = app.get(&url, Some(CUSTOMER)).await;
    assert_eq!(review.body["state"], "failed");
    assert_eq!(review.body["failure"], "timed_out");
    assert_eq!(review.body["usage"]["used"], 0);

    app.deliver_jobs().await;
    let review = app.get(&url, Some(CUSTOMER)).await;
    assert_eq!(review.body["state"], "failed");
    assert_eq!(review.body["usage"]["used"], 0, "refunded once");
    assert_eq!(usage_events(&app), vec![1, -1]);
}

#[tokio::test]
async fn an_unknown_review_is_not_found() {
    let app = app();
    app.sign_up().await;
    let res = app
        .get("/templates/lint/reviews/nope", Some(CUSTOMER))
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, json!({"code": "lint_review_not_found"}));
    assert_eq!(
        app.get("/templates/lint/reviews/nope", None).await.status,
        401
    );
}
