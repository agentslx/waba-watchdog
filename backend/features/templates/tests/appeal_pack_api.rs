//! Seam 1: Appeal Pack API (`GET /templates/catalog/{id}/appeal-pack`,
//! `POST|GET .../appeal-pack/draft`) over stored history from
//! `observation.template_state` readings, with the product flag catalog
//! (`appeal_pack` on, `appeal_pack_ai_text` off by default) and a scripted
//! fake OpenAI-compatible model (wiremock).

mod common;

use common::{CUSTOMER, STRANGER, T0, TestApp, app_with_flags, llm, product_flags};
use infra_event_bus::Envelope;
use serde_json::{Value, json};
use shared_entities::appeal_pack::event_types::APPEAL_DRAFT_REQUESTED;
use shared_entities::entitlements::{Entitlements, Feature, Limit, Limits};
use shared_entities::flag_catalog::{APPEAL_PACK, APPEAL_PACK_AI_TEXT};
use shared_entities::lint::{AiLintUsage, event_types as lint_events};
use shared_entities::observation::{self, TemplateRef, TemplateState};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DAY: i64 = 86_400;
const WABA: &str = "1001";
const ORDER: &str = "3001";
const BODY: &str = "Hi {{1}}, your order {{2}} has shipped.";
const PACK: &str = "/templates/catalog/3001/appeal-pack";
const DRAFT: &str = "/templates/catalog/3001/appeal-pack/draft";

fn reading(category: &str, at: i64) -> TemplateState {
    TemplateState {
        template: TemplateRef {
            waba_id: WABA.into(),
            template_id: ORDER.into(),
            name: Some("order_update".into()),
            language: Some("en_US".into()),
        },
        status: Some("APPROVED".into()),
        category: Some(category.into()),
        correct_category: None,
        previous_category: None,
        content_sha256: "sha-order".into(),
        components: Some(
            json!([{"type": "BODY", "text": BODY, "example": {"body_text": [["Ana", "A-100"]]}}])
                .to_string(),
        ),
        observed_at: at,
    }
}

fn envelope(ws: &str, s: &TemplateState) -> Envelope {
    Envelope::new(
        observation::event_types::TEMPLATE_STATE,
        observation::VERSION,
        s.observed_at,
        s,
    )
    .unwrap()
    .with_id(format!("obs-{}", s.observed_at))
    .workspace(ws)
    .connection("conn-1")
}

fn plan(appeal_pack: bool, ai: Limit) -> Entitlements {
    let mut features = vec![Feature::Lint];
    if appeal_pack {
        features.push(Feature::AppealPack);
    }
    Entitlements {
        limits: Limits {
            wabas: Limit::Count(3),
            phone_numbers: Limit::Count(3),
            monitored_spend_usd: Limit::Count(3000),
            history_days: Limit::Count(90),
            llm_lints_per_month: ai,
            members: Limit::Count(3),
        },
        features,
    }
}

/// Signed up on a Plan, Utility at T0 then Marketing at T0 + 2 days.
async fn reclassified(app: &TestApp, appeal_pack: bool, ai: Limit) -> String {
    let ws = app.sign_up().await;
    app.entitlements_changed(&ws, plan(appeal_pack, ai), T0 - 10)
        .await;
    app.deliver(envelope(&ws, &reading("UTILITY", T0 - 3 * DAY)))
        .await
        .unwrap();
    app.deliver(envelope(&ws, &reading("MARKETING", T0 - DAY)))
        .await
        .unwrap();
    ws
}

fn chat(content: &str) -> Value {
    json!({
        "id": "chatcmpl-fake", "object": "chat.completion", "created": 1, "model": "fake-cheap-model",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 10, "total_tokens": 20}
    })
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

fn app_with_model(server: Option<&MockServer>) -> TestApp {
    app_with_flags(
        server.map(|s| llm(&format!("{}/v1", s.uri()))),
        true,
        product_flags(),
    )
}

fn usage_events(app: &TestApp) -> Vec<i64> {
    app.bus
        .published_of(lint_events::AI_LINT_USAGE)
        .iter()
        .map(|e| e.decode::<AiLintUsage>().unwrap().delta)
        .collect()
}

#[tokio::test]
async fn the_pack_is_assembled_from_stored_history() {
    let app = app_with_model(None);
    reclassified(&app, true, Limit::Count(0)).await;
    let res = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    let b = &res.body;
    assert_eq!(b["template"]["id"], ORDER, "Meta ids stay strings");
    assert_eq!(b["template"]["name"], "order_update");
    let r = &b["reclassification"];
    assert_eq!(r["revision"], 2);
    assert_eq!(r["from"], "UTILITY");
    assert_eq!(r["to"], "MARKETING");
    assert_eq!(r["at"], T0 - DAY);
    assert_eq!(r["deadline"], T0 + 59 * DAY);
    assert_eq!(r["days_left"], 59);
    assert_eq!(r["expired"], false);
    assert_eq!(b["before"]["category"], "UTILITY");
    assert_eq!(b["before"]["components"][0]["text"], BODY);
    assert_eq!(b["after"]["category"], "MARKETING");
    assert_eq!(b["content_unchanged"], true);
    assert_eq!(b["category_history"].as_array().unwrap().len(), 2);
    assert_eq!(b["timeline"][0]["revision"], 1, "oldest first");
    let observed: Vec<&Value> = b["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| &o["category"])
        .collect();
    assert_eq!(observed, vec!["UTILITY", "MARKETING"]);
    assert_eq!(b["evidence"]["unavailable"], Value::Null);
    assert_eq!(b["evidence"]["language"], "en");
    assert_eq!(b["evidence"]["verdict"], "looks_utility");
    let text = b["appeal_text"].as_str().unwrap();
    assert!(text.contains("order_update") && text.contains(BODY));
    assert_eq!(b["ai"]["state"], "disabled", "LLM flag off by default");
    assert_eq!(b["draft"], Value::Null);
    assert_eq!(b["generated_at"], T0);
    assert!(app.bus.published_of(APPEAL_DRAFT_REQUESTED).is_empty());

    // The countdown follows the clock.
    app.clock.advance(60 * DAY);
    let late = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(late.body["reclassification"]["days_left"], 0);
    assert_eq!(late.body["reclassification"]["expired"], true);
}

#[tokio::test]
async fn gates_flag_plan_and_unknown_reclassifications() {
    let app = app_with_model(None);
    assert_eq!(app.get(PACK, None).await.status, 401);
    let stranger = app.get(PACK, Some(STRANGER)).await;
    assert_eq!(stranger.body["code"], "workspace_not_found");

    let ws = reclassified(&app, false, Limit::Count(0)).await;
    let free = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(free.status, 403);
    assert_eq!(free.body["code"], "appeal_pack_not_in_plan");

    app.entitlements_changed(&ws, plan(true, Limit::Count(0)), T0)
        .await;
    assert_eq!(app.get(PACK, Some(CUSTOMER)).await.status, 200);
    let missing = app
        .get("/templates/catalog/9999/appeal-pack", Some(CUSTOMER))
        .await;
    assert_eq!(missing.body["code"], "template_not_found");
    let bad = app
        .get("/templates/catalog/x1/appeal-pack", Some(CUSTOMER))
        .await;
    assert_eq!(bad.body["code"], "template_not_found");
    let not_a_change = app.get(&format!("{PACK}?revision=1"), Some(CUSTOMER)).await;
    assert_eq!(not_a_change.status, 404);
    assert_eq!(not_a_change.body["code"], "reclassification_not_found");
    let chosen = app.get(&format!("{PACK}?revision=2"), Some(CUSTOMER)).await;
    assert_eq!(chosen.status, 200);
    let query = app
        .get(&format!("{PACK}?revision=abc"), Some(CUSTOMER))
        .await;
    assert_eq!(query.body["code"], "invalid_query");

    app.set_flag(APPEAL_PACK, Some(&ws), Some(false)).await;
    let off = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(off.status, 403);
    assert_eq!(off.body["code"], "feature_disabled");
    let draft = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(draft.body["code"], "feature_disabled");
}

#[tokio::test]
async fn without_the_ai_flag_no_model_is_called() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat("{}"))).await;
    let app = app_with_model(Some(&server));
    reclassified(&app, true, Limit::Count(20)).await;
    let res = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["state"], "disabled");
    assert_eq!(res.body["usage"]["used"], 0);
    assert!(server.received_requests().await.unwrap().is_empty());
    assert!(usage_events(&app).is_empty());
}

#[tokio::test]
async fn the_ai_text_is_drafted_as_a_job_and_counted() {
    let answer = json!({"appeal_text": "Hello Meta Support team, please review order_update."});
    let server = model(ResponseTemplate::new(200).set_body_json(chat(&answer.to_string()))).await;
    let app = app_with_model(Some(&server));
    let ws = reclassified(&app, true, Limit::Count(2)).await;
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    let pack = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(pack.body["ai"]["state"], "available");

    let res = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["usage"]["used"], 1);
    let job = &app.bus.published_of(APPEAL_DRAFT_REQUESTED)[0];
    assert!(job.id.starts_with("appeal_pack.draft_requested:"));
    assert!(
        !job.payload.to_string().contains("shipped"),
        "the job carries no content"
    );

    let done = app
        .get(&format!("{DRAFT}?revision=2"), Some(CUSTOMER))
        .await;
    assert_eq!(done.body["state"], "done", "{}", done.body);
    assert_eq!(
        done.body["draft"]["text"],
        "Hello Meta Support team, please review order_update."
    );
    let pack = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(pack.body["draft"]["state"], "done");

    // The model got the pack as data, with the answer schema.
    let request: Value =
        serde_json::from_slice(&server.received_requests().await.unwrap()[0].body).unwrap();
    let sent = request.to_string();
    assert!(sent.contains("appeal_text"));
    assert!(sent.contains("order_update"));
    assert!(sent.contains("json_schema"));

    // A redelivered job is a no-op.
    for e in app.bus.published_of(APPEAL_DRAFT_REQUESTED) {
        app.deliver(e).await.unwrap();
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    assert_eq!(usage_events(&app), vec![1]);

    // A second draft replaces the first; then the month's AI uses are gone.
    let again = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(again.body["usage"]["used"], 2);
    let refused = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(refused.body["state"], "limit_reached");
    let pack = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(pack.body["ai"]["state"], "limit_reached");
}

#[tokio::test]
async fn a_plan_without_ai_uses_keeps_the_fill_in_text() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat("{}"))).await;
    let app = app_with_model(Some(&server));
    let ws = reclassified(&app, true, Limit::Count(0)).await;
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    let pack = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(pack.body["ai"]["state"], "not_in_plan");
    assert!(pack.body["appeal_text"].as_str().unwrap().contains('['));
    let res = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(res.body["state"], "not_in_plan");
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn without_a_model_the_ai_text_is_unavailable() {
    let app = app_with_model(None);
    let ws = reclassified(&app, true, Limit::Count(5)).await;
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    let pack = app.get(PACK, Some(CUSTOMER)).await;
    assert_eq!(pack.body["ai"]["state"], "unavailable");
    let res = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(res.body["state"], "unavailable");
    assert_eq!(res.body["usage"]["used"], 0);
}

#[tokio::test]
async fn a_bad_answer_fails_and_is_given_back() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat("Sure, here you go!"))).await;
    let app = app_with_model(Some(&server));
    let ws = reclassified(&app, true, Limit::Count(5)).await;
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    app.post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    let res = app
        .get(&format!("{DRAFT}?revision=2"), Some(CUSTOMER))
        .await;
    assert_eq!(res.body["state"], "failed");
    assert_eq!(res.body["draft"]["failure"], "invalid_output");
    assert_eq!(res.body["usage"]["used"], 0, "not counted");
    assert_eq!(usage_events(&app), vec![1, -1]);
}

#[tokio::test]
async fn a_draft_never_run_times_out_on_read() {
    let server = model(ResponseTemplate::new(200).set_body_json(chat("{}"))).await;
    let app = app_with_flags(
        Some(llm(&format!("{}/v1", server.uri()))),
        false,
        product_flags(),
    );
    let ws = reclassified(&app, true, Limit::Count(5)).await;
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    let res = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(res.body["state"], "pending");
    let pending = app
        .post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    assert_eq!(pending.body["state"], "pending", "one at a time");
    assert_eq!(pending.body["usage"]["used"], 1, "not counted twice");

    // Switched off while queued: the job fails without the model.
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(false))
        .await;
    for e in app.bus.published_of(APPEAL_DRAFT_REQUESTED) {
        app.deliver(e).await.unwrap();
    }
    assert!(server.received_requests().await.unwrap().is_empty());
    let failed = app
        .get(&format!("{DRAFT}?revision=2"), Some(CUSTOMER))
        .await;
    assert_eq!(failed.body["state"], "failed");
    assert_eq!(failed.body["usage"]["used"], 0);

    // A new one, never delivered, ends as timed out.
    app.set_flag(APPEAL_PACK_AI_TEXT, Some(&ws), Some(true))
        .await;
    app.post(DRAFT, Some(CUSTOMER), json!({"revision": 2}))
        .await;
    app.clock.advance(121);
    let late = app
        .get(&format!("{DRAFT}?revision=2"), Some(CUSTOMER))
        .await;
    assert_eq!(late.body["state"], "failed");
    assert_eq!(late.body["draft"]["failure"], "timed_out");
    assert_eq!(late.body["usage"]["used"], 0);
}
