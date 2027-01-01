//! Seam 1 (ticket 40): Alert Thresholds (app Workspace overrides, admin
//! defaults, audited) and the Playbook editor (per-locale texts, versions,
//! preview); new Alerts use the effective values at creation.

mod common;

use common::seam1::*;
use common::{applied, impending, signal};
use infra_audit::{AuditLog, AuditQuery};
use serde_json::{Value, json};
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

async fn setup() -> (TestApp, String) {
    let app = app();
    let ws = app.sign_up().await;
    (app, ws)
}

fn for_ws(mut s: ReclassificationDetected, ws: &str) -> ReclassificationDetected {
    s.workspace_id = ws.to_owned();
    s
}

fn item<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["thresholds"]
        .as_array()
        .or_else(|| body["items"].as_array())
        .unwrap()
        .iter()
        .find(|t| t["key"] == key)
        .unwrap_or_else(|| panic!("no {key} in {body}"))
}

const MIN_SEVERITY: &str = "reclassification_min_severity";
const FIRST_SEEN: &str = "reclassification_notify_first_seen";

async fn audit_actions(app: &TestApp) -> Vec<(String, String, Option<String>)> {
    AuditLog::new(app.db.clone())
        .list(&AuditQuery::all(50))
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|e| (e.action, e.target, e.reason))
        .collect()
}

#[tokio::test]
async fn the_workspace_sees_every_threshold_with_its_code_default() {
    let (app, _) = setup().await;
    let res = app.get("/alerts/settings", Some(OWNER)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["can_edit"], true);
    let t = item(&res.body, MIN_SEVERITY);
    assert_eq!(t["rule"], "reclassification");
    assert_eq!(t["kind"], "choice");
    assert_eq!(t["options"], json!(["info", "warning", "critical"]));
    assert_eq!(t["code_default"], "info");
    assert_eq!(t["default"], "info");
    assert_eq!(t["override"], Value::Null);
    assert_eq!(t["value"], "info");
    assert_eq!(t["source"], "code");
    let f = item(&res.body, FIRST_SEEN);
    assert_eq!(f["kind"], "bool");
    assert_eq!(f["value"], false);
    assert!(f.get("options").is_none());
}

#[tokio::test]
async fn a_workspace_override_keeps_lower_alerts_in_the_app_only() {
    let (app, ws) = setup().await;
    let res = app
        .send_json(
            "PUT",
            &format!("/alerts/settings/thresholds/{MIN_SEVERITY}"),
            Some(OWNER),
            json!({"value": "warning"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["threshold"]["value"], "warning");
    assert_eq!(res.body["threshold"]["override"], "warning");
    assert_eq!(res.body["threshold"]["source"], "workspace");

    // Applied to Utility = info: shown, not emailed.
    let utility = for_ws(signal(ReclassificationKind::Applied, "UTILITY", 2), &ws);
    app.deliver_sns(&envelope(&utility)).await;
    assert!(app.notifier.sent().is_empty());
    let list = app.get("/alerts", Some(OWNER)).await;
    assert_eq!(list.body["alerts"].as_array().unwrap().len(), 1);

    // Impending to Marketing = warning: emailed.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    assert_eq!(app.notifier.sent().len(), 1);

    // Back to the default: info is emailed again (new Alerts only).
    let res = app
        .send_json(
            "PUT",
            &format!("/alerts/settings/thresholds/{MIN_SEVERITY}"),
            Some(OWNER),
            json!({"value": null}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["threshold"]["source"], "code");
    let mut other = signal(ReclassificationKind::Applied, "AUTHENTICATION", 4);
    other.template_id = "3002".into();
    app.deliver_sns(&envelope(&for_ws(other, &ws))).await;
    assert_eq!(app.notifier.sent().len(), 2);
}

#[tokio::test]
async fn first_seen_reclassifications_are_emailed_when_the_workspace_asks() {
    let (app, ws) = setup().await;
    let mut s = for_ws(applied(1), &ws);
    s.first_seen = true;
    app.deliver_sns(&envelope(&s)).await;
    assert!(app.notifier.sent().is_empty());

    let res = app
        .send_json(
            "PUT",
            &format!("/alerts/settings/thresholds/{FIRST_SEEN}"),
            Some(OWNER),
            json!({"value": true}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let mut s = for_ws(applied(1), &ws);
    s.first_seen = true;
    s.template_id = "3009".into();
    app.deliver_sns(&envelope(&s)).await;
    assert_eq!(app.notifier.sent().len(), 1);
}

#[tokio::test]
async fn workspace_threshold_errors() {
    let (app, ws) = setup().await;
    let put = |key: &str, body: Value, token: Option<&'static str>| {
        let path = format!("/alerts/settings/thresholds/{key}");
        let app = &app;
        async move { app.send_json("PUT", &path, token, body).await }
    };
    let r = put(MIN_SEVERITY, json!({"value": "urgent"}), Some(OWNER)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (422, json!("threshold_invalid_value"))
    );
    let r = put(MIN_SEVERITY, json!({"value": 2}), Some(OWNER)).await;
    assert_eq!(r.body["code"], "threshold_invalid_value");
    let r = put(FIRST_SEEN, json!({"value": 1.5}), Some(OWNER)).await;
    assert_eq!(r.body["code"], "threshold_invalid_value");
    let r = put("nope", json!({"value": true}), Some(OWNER)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (404, json!("threshold_not_found"))
    );
    let r = put(FIRST_SEEN, json!({}), Some(OWNER)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (400, json!("invalid_body"))
    );
    let r = put(FIRST_SEEN, json!({"value": true}), None).await;
    assert_eq!(r.status, 401);
    let r = put(FIRST_SEEN, json!({"value": true}), Some(STRANGER)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (404, json!("workspace_not_found"))
    );
    let r = app.get("/alerts/settings", Some(STRANGER)).await;
    assert_eq!(r.body["code"], "workspace_not_found");

    app.set_flag("alerts", &ws, Some(false)).await;
    let r = app.get("/alerts/settings", Some(OWNER)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (403, json!("feature_disabled"))
    );
    let r = put(FIRST_SEEN, json!({"value": true}), Some(OWNER)).await;
    assert_eq!(r.body["code"], "feature_disabled");
}

#[tokio::test]
async fn budget_warning_percent_stays_at_or_below_the_exceeded_percent() {
    let (app, _) = setup().await;
    let warning = "/alerts/settings/thresholds/budget_warning_percent";
    let exceeded = "/alerts/settings/thresholds/budget_exceeded_percent";

    // Workspace route: lowering exceeded below the effective warning is
    // refused; the admin default (100 here) counts as the other side.
    let r = app
        .send_json("PUT", warning, Some(OWNER), json!({"value": 90}))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = app
        .send_json("PUT", exceeded, Some(OWNER), json!({"value": 89}))
        .await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (422, json!("threshold_invalid_value"))
    );
    // Equal percentages are allowed.
    let r = app
        .send_json("PUT", exceeded, Some(OWNER), json!({"value": 90}))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Admin route: the same rule on the admin defaults.
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/thresholds/budget_exceeded_percent",
            Some(ADMIN),
            json!({"value": 85, "reason": "tighter cap"}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/thresholds/budget_warning_percent",
            Some(ADMIN),
            json!({"value": 90, "reason": "warn earlier"}),
        )
        .await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (422, json!("threshold_invalid_value"))
    );
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/thresholds/budget_warning_percent",
            Some(ADMIN),
            json!({"value": 85, "reason": "match the cap"}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Clearing the Workspace exceeded override would fall back to the
    // admin default (85) while its warning stays 90: refused at set time.
    let r = app
        .send_json("PUT", exceeded, Some(OWNER), json!({"value": null}))
        .await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (422, json!("threshold_invalid_value"))
    );
    // Other keys are unaffected.
    let r = app
        .send_json("PUT", warning, Some(OWNER), json!({"value": null}))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

#[tokio::test]
async fn the_admin_default_applies_unless_the_workspace_overrides_it_and_is_audited() {
    let (app, ws) = setup().await;
    let res = app.get("/alerts/admin/thresholds", Some(ADMIN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    let t = item(&res.body, MIN_SEVERITY);
    assert_eq!(
        (t["value"].clone(), t["source"].clone()),
        (json!("info"), json!("code"))
    );
    assert_eq!(t["admin"], Value::Null);

    let path = format!("/alerts/admin/thresholds/{MIN_SEVERITY}");
    let res = app
        .send_json("PUT", &path, Some(ADMIN), json!({"value": "critical"}))
        .await;
    assert_eq!(
        (res.status, res.body["code"].clone()),
        (400, json!("reason_required"))
    );
    let long = "x".repeat(501);
    let res = app
        .send_json(
            "PUT",
            &path,
            Some(ADMIN),
            json!({"value": "critical", "reason": long}),
        )
        .await;
    assert_eq!(res.body["code"], "reason_too_long");
    let res = app
        .send_json(
            "PUT",
            &path,
            Some(ADMIN),
            json!({"value": "critical", "reason": "too many emails"}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let t = &res.body["threshold"];
    assert_eq!(
        (t["value"].clone(), t["source"].clone()),
        (json!("critical"), json!("admin"))
    );
    assert_eq!(t["admin"]["value"], "critical");
    assert_eq!(t["admin"]["updated_by"]["email"], ADMIN_EMAIL);
    assert_eq!(t["admin"]["reason"], "too many emails");

    // The Workspace sees it as its default.
    let res = app.get("/alerts/settings", Some(OWNER)).await;
    let t = item(&res.body, MIN_SEVERITY);
    assert_eq!(
        (
            t["default"].clone(),
            t["value"].clone(),
            t["source"].clone()
        ),
        (json!("critical"), json!("critical"), json!("admin"))
    );
    // Impending to Marketing (warning) is below critical: not emailed.
    app.deliver_sns(&envelope(&for_ws(impending(3), &ws))).await;
    assert!(app.notifier.sent().is_empty());

    // A Workspace override wins over the admin default.
    app.send_json(
        "PUT",
        &format!("/alerts/settings/thresholds/{MIN_SEVERITY}"),
        Some(OWNER),
        json!({"value": "info"}),
    )
    .await;
    let mut s = for_ws(impending(4), &ws);
    s.template_id = "3005".into();
    app.deliver_sns(&envelope(&s)).await;
    assert_eq!(app.notifier.sent().len(), 1);

    // Clear the default; clearing again changes nothing.
    app.clock.advance(60);
    let res = app
        .send_json(
            "PUT",
            &path,
            Some(ADMIN),
            json!({"value": null, "reason": "back"}),
        )
        .await;
    assert_eq!(res.body["threshold"]["source"], "code");
    app.send_json(
        "PUT",
        &path,
        Some(ADMIN),
        json!({"value": null, "reason": "again"}),
    )
    .await;
    let target = format!("threshold.{MIN_SEVERITY}");
    assert_eq!(
        audit_actions(&app).await,
        vec![
            (
                "alerts.threshold.cleared".into(),
                target.clone(),
                Some("back".into())
            ),
            (
                "alerts.threshold.set".into(),
                target,
                Some("too many emails".into())
            ),
        ]
    );
}

#[tokio::test]
async fn admin_routes_need_an_admin() {
    let (app, _) = setup().await;
    for path in [
        "/alerts/admin/thresholds",
        "/alerts/admin/playbooks",
        "/alerts/admin/playbooks/applied_marketing",
    ] {
        assert_eq!(app.get(path, None).await.status, 401, "{path}");
        let r = app.get(path, Some(OWNER)).await;
        assert_eq!(
            (r.status, r.body["code"].clone()),
            (403, json!("forbidden")),
            "{path}"
        );
    }
    let r = app
        .send_json(
            "PUT",
            &format!("/alerts/admin/thresholds/{FIRST_SEEN}"),
            Some(OWNER),
            json!({"value": true, "reason": "x"}),
        )
        .await;
    assert_eq!(r.status, 403);
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/playbooks/applied_marketing",
            Some(OWNER),
            json!({"content": {}, "reason": "x"}),
        )
        .await;
    assert_eq!(r.status, 403);
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/thresholds/nope",
            Some(ADMIN),
            json!({"value": true, "reason": "x"}),
        )
        .await;
    assert_eq!(r.body["code"], "threshold_not_found");
}

#[tokio::test]
async fn the_editor_lists_variants_with_built_in_texts_in_every_locale() {
    let (app, _) = setup().await;
    let res = app.get("/alerts/admin/playbooks", Some(ADMIN)).await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.body["locales"],
        json!(["en", "es-419", "pt-BR", "id", "zh-CN", "vi"])
    );
    let items = res.body["items"].as_array().unwrap();
    let variants: Vec<&str> = items
        .iter()
        .map(|i| i["variant"].as_str().unwrap())
        .collect();
    assert_eq!(
        variants,
        [
            "impending_marketing",
            "impending_other",
            "applied_marketing",
            "applied_other",
            "quality_yellow",
            "quality_red",
            "budget_warning",
            "budget_exceeded",
            "frequency_cap"
        ]
    );
    assert_eq!(items[2]["alert_type"], "reclassification_applied");
    assert_eq!(
        items[2]["steps"],
        json!([
            "review_template",
            "appeal",
            "resubmit_rewrite",
            "expect_cost",
            "watch_frequency_cap"
        ])
    );
    assert_eq!(items[2]["version"], Value::Null);

    let d = app
        .get("/alerts/admin/playbooks/applied_marketing", Some(ADMIN))
        .await;
    assert_eq!(d.status, 200, "{}", d.body);
    assert_eq!(
        d.body["placeholders"],
        json!([
            "template", "from", "to", "waba", "deadline", "phone", "budget", "spent", "percent",
            "date", "scope"
        ])
    );
    for l in ["en", "es-419", "pt-BR", "id", "zh-CN", "vi"] {
        let b = &d.body["built_in"][l];
        assert!(
            b["what"].as_str().unwrap().contains("{template}"),
            "{l}: {b}"
        );
        assert!(
            b["steps"]["appeal"]
                .as_str()
                .unwrap()
                .contains("{deadline}"),
            "{l}"
        );
    }
    assert_eq!(d.body["content"], json!({}));
    assert_eq!(d.body["history"], json!([]));
    let r = app.get("/alerts/admin/playbooks/nope", Some(ADMIN)).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (404, json!("playbook_not_found"))
    );
}

fn vi_what() -> Value {
    json!({"vi": {"what": "  Mẫu {template} đã chuyển sang {to} (WABA {waba}).  ", "steps": {"appeal": "Kháng nghị trước {deadline}."}}})
}

#[tokio::test]
async fn saved_texts_apply_to_new_alerts_per_locale_with_built_in_fallback() {
    let (app, ws) = setup().await;
    app.set_language("vi").await;
    // Opened before the edit: keeps the built-in texts.
    app.deliver_sns(&envelope(&for_ws(applied(1), &ws))).await;
    let before = app.get("/alerts", Some(OWNER)).await.body["alerts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = app
        .send_json(
            "PUT",
            "/alerts/admin/playbooks/applied_marketing",
            Some(ADMIN),
            json!({"content": vi_what(), "reason": "clearer", "base_version": null}),
        )
        .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["version"], 1);
    assert_eq!(
        res.body["content"]["vi"]["what"],
        "Mẫu {template} đã chuyển sang {to} (WABA {waba})."
    );
    assert_eq!(res.body["history"][0]["by"]["email"], ADMIN_EMAIL);
    assert_eq!(res.body["history"][0]["customized_locales"], json!(["vi"]));

    let mut s = for_ws(applied(2), &ws);
    s.template_id = "3002".into();
    // A later second: Alert ids of one second sort by hash.
    app.clock.advance(1);
    app.deliver_sns(&envelope(&s)).await;
    let list = app.get("/alerts", Some(OWNER)).await;
    let new_id = list.body["alerts"][0]["id"].as_str().unwrap().to_owned();
    assert_ne!(new_id, before, "{}", list.body);

    let vi = app
        .get(&format!("/alerts/{new_id}?locale=vi"), Some(OWNER))
        .await;
    assert_eq!(
        vi.body["playbook"]["what"],
        "Mẫu order_update đã chuyển sang Marketing (WABA 1001)."
    );
    let steps = vi.body["playbook"]["steps"].as_array().unwrap();
    let appeal = steps[1]["text"].as_str().unwrap();
    assert!(appeal.starts_with("Kháng nghị trước 20"), "{appeal}");
    assert_eq!(steps[1]["link"]["kind"], "appeal");
    // Fields not edited stay built-in (Vietnamese catalog).
    let why_vi = vi.body["playbook"]["why"].as_str().unwrap().to_owned();
    assert!(!why_vi.is_empty() && !why_vi.contains('{'));
    // Another locale: built-in.
    let en = app
        .get(&format!("/alerts/{new_id}?locale=en"), Some(OWNER))
        .await;
    assert!(
        en.body["playbook"]["what"]
            .as_str()
            .unwrap()
            .starts_with("Meta moved")
    );
    // The older Alert keeps its texts.
    let old = app
        .get(&format!("/alerts/{before}?locale=vi"), Some(OWNER))
        .await;
    assert_ne!(old.body["playbook"]["what"], vi.body["playbook"]["what"]);
    // The email (owner speaks vi) has the new texts.
    let sent = app.notifier.sent();
    let (_, last) = sent.last().unwrap();
    assert!(
        last.body
            .contains("Mẫu order_update đã chuyển sang Marketing"),
        "{}",
        last.body
    );

    // Back to built-in: a new version with no texts.
    let res = app
        .send_json(
            "PUT",
            "/alerts/admin/playbooks/applied_marketing",
            Some(ADMIN),
            json!({"content": {}, "reason": "revert", "base_version": 1}),
        )
        .await;
    assert_eq!(res.body["version"], 2);
    assert_eq!(res.body["content"], json!({}));
    assert_eq!(res.body["history"].as_array().unwrap().len(), 2);
    let list = app.get("/alerts/admin/playbooks", Some(ADMIN)).await;
    assert_eq!(list.body["items"][2]["version"], 2);
    assert_eq!(list.body["items"][2]["customized_locales"], json!([]));
    // The Alert created under version 1 still shows version 1's texts.
    let again = app
        .get(&format!("/alerts/{new_id}?locale=vi"), Some(OWNER))
        .await;
    assert_eq!(again.body["playbook"]["what"], vi.body["playbook"]["what"]);

    let actions: Vec<(String, String)> = audit_actions(&app)
        .await
        .into_iter()
        .map(|(a, t, _)| (a, t))
        .collect();
    assert_eq!(
        actions,
        vec![
            (
                "alerts.playbook.saved".into(),
                "playbook.applied_marketing".into()
            ),
            (
                "alerts.playbook.saved".into(),
                "playbook.applied_marketing".into()
            ),
        ]
    );
}

#[tokio::test]
async fn saving_checks_the_base_version_and_the_texts() {
    let (app, _) = setup().await;
    let path = "/alerts/admin/playbooks/impending_other";
    let save = |body: Value| {
        let app = &app;
        async move { app.send_json("PUT", path, Some(ADMIN), body).await }
    };
    let ok = save(json!({"content": {"en": {"why": "Cost."}}, "reason": "r"})).await;
    assert_eq!(ok.status, 200, "{}", ok.body);
    // Stale editor.
    let r = save(json!({"content": {}, "reason": "r", "base_version": null})).await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (409, json!("playbook_conflict"))
    );
    let r = save(json!({"content": {}, "reason": "r", "base_version": 7})).await;
    assert_eq!(r.body["code"], "playbook_conflict");

    let cases = [
        (json!({"fr": {"why": "x"}}), "playbook_unknown_locale"),
        (
            json!({"en": {"steps": {"appeal": "x"}}}),
            "playbook_unknown_step",
        ),
        (
            json!({"en": {"steps": {"nope": "x"}}}),
            "playbook_unknown_step",
        ),
        (
            json!({"en": {"why": "Hi {name}"}}),
            "playbook_unknown_placeholder",
        ),
        (
            json!({"en": {"why": "Hi {template"}}),
            "playbook_unknown_placeholder",
        ),
        (
            json!({"en": {"why": "a } b"}}),
            "playbook_unknown_placeholder",
        ),
        (
            json!({"en": {"why": "x".repeat(1001)}}),
            "playbook_text_too_long",
        ),
        (
            json!({"en": {"why": "bell \u{7}"}}),
            "playbook_text_invalid",
        ),
    ];
    for (content, code) in cases {
        let r = save(json!({"content": content, "reason": "r", "base_version": 1})).await;
        assert_eq!(
            (r.status, r.body["code"].clone()),
            (422, json!(code)),
            "{content}"
        );
    }
    let r = save(json!({"content": {}, "base_version": 1})).await;
    assert_eq!(r.body["code"], "reason_required");
    let r = save(json!({"reason": "r"})).await;
    assert_eq!(r.body["code"], "invalid_body");
    let r = app
        .send_json(
            "PUT",
            "/alerts/admin/playbooks/nope",
            Some(ADMIN),
            json!({"content": {}, "reason": "r"}),
        )
        .await;
    assert_eq!(r.body["code"], "playbook_not_found");
}

#[tokio::test]
async fn preview_renders_a_sample_alert_with_unsaved_texts() {
    let (app, _) = setup().await;
    let path = "/alerts/admin/playbooks/applied_marketing/preview";
    let r = app
        .send_json(
            "POST",
            path,
            Some(ADMIN),
            json!({"content": vi_what(), "locale": "vi"}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["locale"], "vi");
    assert_eq!(
        r.body["what"],
        "Mẫu order_update đã chuyển sang Marketing (WABA 1001)."
    );
    assert!(r.body["title"].as_str().unwrap().contains("order_update"));
    assert_eq!(r.body["steps"].as_array().unwrap().len(), 5);
    assert_eq!(r.body["steps"][1]["link"]["kind"], "appeal");
    assert!(!r.body["labels"]["next_steps"].as_str().unwrap().is_empty());
    // Not saved.
    let d = app
        .get("/alerts/admin/playbooks/applied_marketing", Some(ADMIN))
        .await;
    assert_eq!(d.body["version"], Value::Null);

    // Without texts: the built-in Playbook, any locale.
    let r = app
        .send_json("POST", path, Some(ADMIN), json!({"locale": "en"}))
        .await;
    assert!(r.body["what"].as_str().unwrap().starts_with("Meta moved"));
    let r = app
        .send_json("POST", path, Some(ADMIN), json!({"locale": "fr"}))
        .await;
    assert_eq!(
        (r.status, r.body["code"].clone()),
        (422, json!("playbook_unknown_locale"))
    );
    let r = app
        .send_json(
            "POST",
            path,
            Some(ADMIN),
            json!({"content": {"en": {"why": "{x}"}}, "locale": "en"}),
        )
        .await;
    assert_eq!(r.body["code"], "playbook_unknown_placeholder");
    let r = app
        .send_json("POST", path, Some(OWNER), json!({"locale": "en"}))
        .await;
    assert_eq!(r.status, 403);
}
