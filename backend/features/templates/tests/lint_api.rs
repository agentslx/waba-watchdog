//! Seam 1: `GET/POST /templates/lint` (Lint a Template draft, monthly Lint
//! Entitlement) and the `entitlements.changed` subscription.

mod common;

use common::{CUSTOMER, STRANGER, T0, app, entitlements, lint_body};
use serde_json::json;

const MARKETING: &str = "Hi {{1}}! Hurry, get 30% off with promo code XMAS. Shop now 🎁🎉";

#[tokio::test]
async fn lint_needs_a_signed_in_user_with_a_workspace() {
    let app = app();
    assert_eq!(app.get("/templates/lint", None).await.status, 401);
    let res = app
        .post("/templates/lint", None, lint_body("en", "Hi", json!({})))
        .await;
    assert_eq!(res.status, 401);
    let res = app.get("/templates/lint", Some(STRANGER)).await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, json!({"code": "workspace_not_found"}));
}

#[tokio::test]
async fn a_marketing_draft_gets_highlighted_findings_and_counts_one_lint() {
    let app = app();
    app.sign_up().await;

    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("en_US", MARKETING, json!({"1": "Ana"})),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let b = &res.body;
    assert_eq!(b["language"], "en");
    assert_eq!(b["verdict"], "likely_marketing");
    let findings = b["findings"].as_array().unwrap();
    let urgency = findings
        .iter()
        .find(|f| f["rule_id"] == "urgency")
        .expect("urgency finding");
    assert_eq!(urgency["source"], "rules");
    assert_eq!(urgency["signal"], "urgency");
    assert_eq!(urgency["severity"], "high");
    assert_eq!(urgency["text"], "Hurry");
    assert_eq!(
        urgency["location"],
        json!({"part": "body", "start": 10, "end": 15})
    );
    assert!(
        urgency["rewrite"]
            .as_str()
            .unwrap()
            .contains("time pressure")
    );
    for id in ["discount-amount", "discount", "call-to-action", "emoji"] {
        assert!(
            findings.iter().any(|f| f["rule_id"] == id),
            "{id} missing: {b}"
        );
    }
    assert_eq!(
        b["usage"],
        json!({"period": "2027-01", "used": 1, "limit": "unlimited", "remaining": null})
    );

    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.status, 200);
    assert_eq!(
        info.body["languages"],
        json!(["en", "es-419", "pt-BR", "id", "zh-CN", "vi"])
    );
    assert_eq!(info.body["usage"]["used"], 1);
}

#[tokio::test]
async fn a_utility_draft_in_vietnamese_looks_utility() {
    let app = app();
    app.sign_up().await;
    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            json!({
                "language": "vi",
                "draft": {
                    "header": "Cập nhật đơn hàng",
                    "body": "Chào {{1}}, đơn hàng {{2}} của bạn đã được gửi đi và dự kiến giao vào {{3}}.",
                    "footer": "",
                    "buttons": ["Theo dõi đơn hàng"]
                },
                "samples": {"1": "Lan", "2": "A-1042", "3": "05/01/2027"}
            }),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["verdict"], "looks_utility");
    assert_eq!(res.body["findings"], json!([]));
}

#[tokio::test]
async fn sample_findings_name_their_variable() {
    let app = app();
    app.sign_up().await;
    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body(
                "es-419",
                "Hola {{1}}, {{2}}",
                json!({"1": "Ana", "2": "¡no te lo pierdas!"}),
            ),
        )
        .await;
    assert_eq!(res.status, 200);
    let f = &res.body["findings"][0];
    assert_eq!(f["rule_id"], "urgency");
    assert_eq!(
        f["location"],
        json!({"part": "sample", "variable": "2", "start": 1, "end": 17})
    );
}

#[tokio::test]
async fn bad_input_is_refused_and_not_counted() {
    let app = app();
    app.sign_up().await;
    let res = app
        .post("/templates/lint", Some(CUSTOMER), json!({"body": "x"}))
        .await;
    assert_eq!(res.status, 400);
    assert_eq!(res.body, json!({"code": "invalid_body"}));

    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("de", "Hallo", json!({})),
        )
        .await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body, json!({"code": "lint_language_unsupported"}));

    for body in ["   ".to_owned(), "a".repeat(1025)] {
        let res = app
            .post(
                "/templates/lint",
                Some(CUSTOMER),
                lint_body("en", &body, json!({})),
            )
            .await;
        assert_eq!(res.status, 422);
        assert_eq!(res.body, json!({"code": "lint_draft_invalid"}));
    }
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["usage"]["used"], 0);
}

#[tokio::test]
async fn a_plan_without_lint_is_refused_with_its_usage() {
    let app = app();
    let ws = app.sign_up().await;
    app.post(
        "/templates/lint",
        Some(CUSTOMER),
        lint_body("en", "Hi", json!({})),
    )
    .await;

    app.entitlements_changed(&ws, entitlements(false), T0).await;
    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("en", "Hi", json!({})),
        )
        .await;
    assert_eq!(res.status, 403);
    assert_eq!(
        res.body,
        json!({"code": "lint_not_in_plan",
               "usage": {"period": "2027-01", "used": 1, "limit": null, "remaining": 0}})
    );
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["usage"]["limit"], json!(null));

    // An older snapshot never replaces a newer one.
    app.entitlements_changed(&ws, entitlements(true), T0 - 60)
        .await;
    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("en", "Hi", json!({})),
        )
        .await;
    assert_eq!(res.status, 403);

    app.entitlements_changed(&ws, entitlements(true), T0 + 60)
        .await;
    let res = app
        .post(
            "/templates/lint",
            Some(CUSTOMER),
            lint_body("en", "Hi", json!({})),
        )
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body["usage"]["used"], 2);
}

#[tokio::test]
async fn usage_is_counted_per_calendar_month() {
    let app = app();
    let _ws = app.sign_up().await;
    for _ in 0..3 {
        let res = app
            .post(
                "/templates/lint",
                Some(CUSTOMER),
                lint_body("en", "Hi", json!({})),
            )
            .await;
        assert_eq!(res.status, 200);
    }
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["usage"]["used"], 3);

    app.clock.advance(20 * infra_clock::DAY);
    let info = app.get("/templates/lint", Some(CUSTOMER)).await;
    assert_eq!(info.body["usage"]["period"], "2027-02");
    assert_eq!(info.body["usage"]["used"], 0);
}
