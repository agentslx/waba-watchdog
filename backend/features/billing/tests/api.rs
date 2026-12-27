//! Seam 1: the Plan read API, usage vs Entitlements and
//! "over limit" flags. Going over never blocks anything.

mod common;

use billing::data::datasources::db_datasource::{MonthlyUsageRow, UsageGaugesRow};
use common::{ANN, BEN, T0, app};
use infra_clock::DAY;
use infra_event_bus::Envelope;
use infra_runtime::testing::sns_event;
use serde_json::json;

const WS: &str = "ws_ann";

async fn set_usage(app: &common::TestApp, wabas: u64, phones: u64, spend_micros: i64, lints: i64) {
    app.db
        .table::<UsageGaugesRow>()
        .put(&UsageGaugesRow {
            workspace_id: WS.to_owned(),
            wabas,
            phone_numbers: phones,
            members: 1,
        })
        .await
        .unwrap();
    app.db
        .table::<MonthlyUsageRow>()
        .put(&MonthlyUsageRow {
            workspace_id: WS.to_owned(),
            period: "2027-01".to_owned(),
            monitored_spend_usd_micros: spend_micros,
            llm_lints: lints,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn without_a_token_is_401() {
    let app = app().await;
    let res = app.get("/billing", &[]).await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body["code"], "unauthorized");
}

#[tokio::test]
async fn workspace_refusal_is_passed_on_with_its_code() {
    let app = app().await;
    app.workspace_refuses(BEN, 403, "email_not_verified").await;
    let res = app.billing(BEN).await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body["code"], "email_not_verified");
    assert!(app.bus.published().is_empty());
}

#[tokio::test]
async fn workspace_api_down_is_503() {
    let app = app().await;
    app.workspace_refuses(ANN, 500, "internal").await;
    let res = app.billing(ANN).await;
    assert_eq!(res.status, 503);
    assert_eq!(res.body["code"], "billing_unavailable");
}

#[tokio::test]
async fn fresh_workspace_has_zero_usage_and_one_member() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;

    let b = app.billing(ANN).await.body;

    assert_eq!(
        b["usage"],
        json!({"period": "2027-01", "wabas": 0, "phone_numbers": 0,
               "monitored_spend_usd": 0.0, "llm_lints": 0, "members": 1})
    );
    assert_eq!(b["any_over_limit"], false);
}

#[tokio::test]
async fn usage_over_free_limits_is_flagged_not_blocked() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.clock.set(T0 + 20 * DAY); // trial over: Free (1 WABA, 1 number, $300)
    set_usage(&app, 2, 1, 450_500_000, 0).await;

    let res = app.billing(ANN).await;

    assert_eq!(res.status, 200);
    let b = &res.body;
    assert_eq!(b["plan"], "free");
    assert_eq!(b["usage"]["wabas"], 2);
    assert_eq!(b["usage"]["monitored_spend_usd"], 450.5);
    assert_eq!(
        b["over_limit"],
        json!({"wabas": true, "phone_numbers": false, "monitored_spend_usd": true,
               "llm_lints_per_month": false, "members": false})
    );
    assert_eq!(b["any_over_limit"], true);
}

#[tokio::test]
async fn the_same_usage_fits_the_pro_trial() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    set_usage(&app, 2, 1, 450_500_000, 3).await;

    let b = app.billing(ANN).await.body;

    assert_eq!(b["any_over_limit"], false);
    assert_eq!(b["usage"]["llm_lints"], 3);
}

#[tokio::test]
async fn monthly_usage_restarts_each_month() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    set_usage(&app, 1, 1, 9_000_000, 5).await;
    app.days(31); // 2027-02

    let b = app.billing(ANN).await.body;

    assert_eq!(b["usage"]["period"], "2027-02");
    assert_eq!(b["usage"]["monitored_spend_usd"], 0.0);
    assert_eq!(b["usage"]["llm_lints"], 0);
    assert_eq!(b["usage"]["wabas"], 1);
}

#[tokio::test]
async fn there_is_no_internal_read_of_other_workspaces() {
    let app = app().await;
    app.deliver_workspace_created(WS, T0).await;

    // Other domains keep a copy from `entitlements.changed` instead.
    for headers in [
        vec![("x-internal-token", "anything")],
        vec![("authorization", "Bearer token-ann")],
    ] {
        let res = app
            .get(&format!("/billing/internal/workspaces/{WS}"), &headers)
            .await;
        assert_eq!(res.status, 404);
    }
}

#[tokio::test]
async fn unknown_event_types_are_ignored() {
    let app = app().await;
    let other = Envelope::new("observation.message_status", 1, T0, &json!({})).unwrap();
    app.lambda(sns_event(&[other])).await.unwrap();
    assert!(app.bus.published().is_empty());
}

#[tokio::test]
async fn http_still_works_through_the_lambda_dispatcher() {
    let app = app().await;
    // The Lambda with event + schedule handlers still serves HTTP (no token -> 401).
    let res = app
        .lambda(json!({
            "version": "2.0", "routeKey": "$default", "rawPath": "/billing", "rawQueryString": "",
            "headers": {"host": "example.test"},
            "requestContext": {"accountId": "0", "apiId": "a", "domainName": "example.test",
                "domainPrefix": "example", "http": {"method": "GET", "path": "/billing",
                "protocol": "HTTP/1.1", "sourceIp": "127.0.0.1", "userAgent": "t"},
                "requestId": "r", "routeKey": "$default", "stage": "$default",
                "time": "01/Jan/2027:00:00:00 +0000", "timeEpoch": 0},
            "isBase64Encoded": false
        }))
        .await
        .unwrap();
    assert_eq!(res["statusCode"], 401);
}

#[tokio::test]
async fn behind_the_edge_the_client_token_comes_in_x_client_authorization() {
    // The edge Worker signs SigV4 into `Authorization` and moves the
    // caller's bearer token to `X-Client-Authorization`.
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;

    let res = app
        .get(
            "/billing",
            &[
                ("x-client-authorization", &format!("Bearer {ANN}")),
                (
                    "authorization",
                    "AWS4-HMAC-SHA256 Credential=fake, Signature=fake",
                ),
            ],
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["workspace_id"], WS);
}

#[tokio::test]
async fn the_bearer_scheme_is_case_insensitive() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;

    for scheme in ["bearer", "BEARER"] {
        let res = app
            .get("/billing", &[("authorization", &format!("{scheme} {ANN}"))])
            .await;

        assert_eq!(res.status, 200, "{scheme}: {}", res.body);
        assert_eq!(res.body["workspace_id"], WS);
    }
}

fn ai_lint(delta: i64, event_id: &str) -> Envelope {
    let usage = shared_entities::lint::AiLintUsage {
        workspace_id: WS.to_owned(),
        period: "2027-01".to_owned(),
        delta,
        event_id: event_id.to_owned(),
    };
    Envelope::new(
        shared_entities::lint::event_types::AI_LINT_USAGE,
        shared_entities::lint::VERSION,
        T0,
        &usage,
    )
    .unwrap()
    .with_id(event_id)
    .workspace(WS)
}

#[tokio::test]
async fn ai_lints_reported_by_templates_show_in_the_usage_once_per_event() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    let counted = ai_lint(1, "lint_review.r1.counted");
    app.lambda(sns_event(&[
        counted.clone(),
        ai_lint(1, "lint_review.r2.counted"),
    ]))
    .await
    .unwrap();
    // Redelivery, then a failed review given back.
    app.lambda(sns_event(&[
        counted,
        ai_lint(-1, "lint_review.r2.refunded"),
    ]))
    .await
    .unwrap();
    let b = app.billing(ANN).await.body;
    assert_eq!(b["usage"]["llm_lints"], 1);
}
