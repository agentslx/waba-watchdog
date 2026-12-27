//! Seam 1: the operator's Lint rule editor (`/templates/admin/lint-rules`),
//! audited, and its effect on Lints without a deploy.

mod common;

use common::{ADMIN, CUSTOMER, T0, app, lint_body};
use infra_audit::{AuditLog, AuditQuery};
use serde_json::{Value, json};

fn ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

fn rule_body(terms: &[&str]) -> Value {
    json!({
        "kind": "phrase",
        "signal": "promotion",
        "severity": "high",
        "terms": terms,
        "rewrite": "Describe the order, not the shop.",
        "note": "Seasonal wording.",
        "reason": "Christmas campaign drafts"
    })
}

#[tokio::test]
async fn only_two_step_verified_admins_reach_the_editor() {
    let app = app();
    let path = "/templates/admin/lint-rules?language=en";
    assert_eq!(app.get(path, None).await.status, 401);
    let res = app.get(path, Some(CUSTOMER)).await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body, json!({"code": "forbidden"}));
    let res = app
        .put(
            "/templates/admin/lint-rules/en/xmas",
            Some(CUSTOMER),
            rule_body(&["xmas"]),
        )
        .await;
    assert_eq!(res.status, 403);
}

#[tokio::test]
async fn every_language_starts_with_the_default_rules() {
    let app = app();
    for language in ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] {
        let res = app
            .get(
                &format!("/templates/admin/lint-rules?language={language}"),
                Some(ADMIN),
            )
            .await;
        assert_eq!(res.status, 200, "{language}");
        assert_eq!(res.body["language"], language);
        assert_eq!(ids(&res.body).len(), 10, "{language}");
        let promo = &res.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "promotion")
            .unwrap()
            .clone();
        assert_eq!(promo["kind"], "phrase");
        assert_eq!(promo["enabled"], true);
        assert!(!promo["terms"].as_array().unwrap().is_empty());
    }
    let res = app
        .get("/templates/admin/lint-rules?language=de", Some(ADMIN))
        .await;
    assert_eq!(res.status, 422);
    assert_eq!(res.body, json!({"code": "lint_language_unsupported"}));
    assert_eq!(
        app.get("/templates/admin/lint-rules", Some(ADMIN))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn a_new_rule_applies_to_the_next_lint_and_is_audited() {
    let app = app();
    app.sign_up().await;
    let draft = lint_body("en", "Your xmas order {{1}} shipped.", json!({"1": "A-1"}));
    let before = app
        .post("/templates/lint", Some(CUSTOMER), draft.clone())
        .await;
    assert_eq!(before.body["verdict"], "looks_utility");

    let res = app
        .put(
            "/templates/admin/lint-rules/en/seasonal",
            Some(ADMIN),
            rule_body(&["xmas"]),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["id"], "seasonal");
    assert_eq!(res.body["updated_by"], "op@watchdog.example");
    assert_eq!(res.body["updated_at"], T0);

    let after = app.post("/templates/lint", Some(CUSTOMER), draft).await;
    assert_eq!(after.body["verdict"], "likely_marketing");
    let f = &after.body["findings"][0];
    assert_eq!(f["rule_id"], "seasonal");
    assert_eq!(f["text"], "xmas");
    assert_eq!(f["rewrite"], "Describe the order, not the shop.");
    assert_eq!(f["note"], "Seasonal wording.");

    let page = AuditLog::new(app.db.clone())
        .list(&AuditQuery::all(10))
        .await
        .unwrap();
    let entry = &page.items[0];
    assert_eq!(entry.action, "lint_rule.set");
    assert_eq!(entry.target, "lint_rule.en.seasonal");
    assert_eq!(entry.actor.email, "op@watchdog.example");
    assert_eq!(entry.before, Value::Null);
    assert_eq!(entry.after["terms"], json!(["xmas"]));
    assert_eq!(entry.reason.as_deref(), Some("Christmas campaign drafts"));
}

#[tokio::test]
async fn disabling_or_deleting_a_default_rule_stops_its_findings() {
    let app = app();
    app.sign_up().await;
    let draft = lint_body("en", "Shop now for order {{1}}.", json!({"1": "A-1"}));
    let res = app
        .post("/templates/lint", Some(CUSTOMER), draft.clone())
        .await;
    assert_eq!(res.body["findings"][0]["rule_id"], "call-to-action");

    let rules = app
        .get("/templates/admin/lint-rules?language=en", Some(ADMIN))
        .await;
    let mut cta = rules.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "call-to-action")
        .unwrap()
        .clone();
    let obj = cta.as_object_mut().unwrap();
    for k in ["id", "language", "updated_at", "updated_by"] {
        obj.remove(k);
    }
    obj.insert("enabled".into(), json!(false));
    let res = app
        .put(
            "/templates/admin/lint-rules/en/call-to-action",
            Some(ADMIN),
            cta,
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let res = app
        .post("/templates/lint", Some(CUSTOMER), draft.clone())
        .await;
    assert_eq!(res.body["findings"], json!([]));

    app.clock.advance(60);
    let res = app
        .delete(
            "/templates/admin/lint-rules/en/call-to-action?reason=too%20noisy",
            Some(ADMIN),
        )
        .await;
    assert_eq!(res.status, 204);
    let rules = app
        .get("/templates/admin/lint-rules?language=en", Some(ADMIN))
        .await;
    // Deleted defaults are not seeded again.
    assert!(!ids(&rules.body).contains(&"call-to-action".to_owned()));
    assert_eq!(ids(&rules.body).len(), 9);
    let res = app
        .delete("/templates/admin/lint-rules/en/call-to-action", Some(ADMIN))
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body, json!({"code": "lint_rule_not_found"}));

    let page = AuditLog::new(app.db.clone())
        .list(&AuditQuery::all(10))
        .await
        .unwrap();
    assert_eq!(page.items[0].action, "lint_rule.delete");
    assert_eq!(page.items[0].reason.as_deref(), Some("too noisy"));
}

#[tokio::test]
async fn invalid_rules_are_refused() {
    let app = app();
    let put = |id: &'static str, body: Value| {
        let app = &app;
        async move {
            app.put(
                &format!("/templates/admin/lint-rules/en/{id}"),
                Some(ADMIN),
                body,
            )
            .await
        }
    };
    let cases = [
        ("Bad_Id", rule_body(&["x"]), "lint_rule_invalid_id"),
        ("ok", rule_body(&[]), "lint_rule_invalid_terms"),
        (
            "ok",
            json!({"kind": "pattern", "signal": "discount", "severity": "high",
                   "terms": ["(unclosed"], "rewrite": "r"}),
            "lint_rule_invalid_pattern",
        ),
        (
            "ok",
            json!({"kind": "phrase", "signal": "discount", "severity": "high",
                   "terms": ["x"], "rewrite": " "}),
            "lint_rule_invalid_rewrite",
        ),
        (
            "ok",
            json!({"kind": "emoji", "signal": "emoji", "severity": "low",
                   "threshold": 99, "rewrite": "r"}),
            "lint_rule_invalid_threshold",
        ),
    ];
    for (id, body, code) in cases {
        let res = put(id, body).await;
        assert_eq!(res.status, 422, "{code}");
        assert_eq!(res.body, json!({"code": code}));
    }
    let res = put("ok", json!({"kind": "nope"})).await;
    assert_eq!(res.status, 400);
    assert_eq!(res.body, json!({"code": "invalid_body"}));
}
