//! Seam 1: an admin overrides a Workspace's Plan or single Entitlements
//! (with reason, optional expiry). Billing applies the overrides on top of
//! the Plan's Entitlements, publishes `entitlements.changed` and writes an
//! audit entry for every change.

mod common;

use std::collections::HashSet;

use common::{ANN, OP, T0, app};
use infra_clock::DAY;
use serde_json::{Value, json};
use shared_entities::entitlements::{
    ChangeReason, EntitlementsChanged, Feature, Limit, PlanId, event_types,
};

const WS: &str = "ws_ann";

fn changes(app: &common::TestApp) -> Vec<(String, EntitlementsChanged)> {
    app.bus
        .published_of(event_types::ENTITLEMENTS_CHANGED)
        .into_iter()
        .map(|e| (e.id.clone(), e.decode().unwrap()))
        .collect()
}

/// A Workspace on its Pro trial (first read started it).
async fn on_trial() -> common::TestApp {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    assert_eq!(app.billing(ANN).await.status, 200);
    app
}

fn has(body: &Value, feature: &str) -> bool {
    body["entitlements"]["features"]
        .as_array()
        .unwrap()
        .contains(&json!(feature))
}

#[tokio::test]
async fn plan_override_applies_publishes_and_audits() {
    let app = on_trial().await;
    app.clock.advance(60);

    let res = app
        .set_override(
            WS,
            OP,
            json!({"target": "plan", "value": "agency", "reason": "Agency pilot"}),
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["plan"], "agency");
    assert_eq!(res.body["base_plan"], "free");
    assert_eq!(
        res.body["overrides"],
        json!([{
            "target": "plan", "value": "agency", "reason": "Agency pilot",
            "set_by": {"id": "user_op", "email": "op@watchdog.example"},
            "set_at": T0 + 60, "expires_at": null
        }])
    );

    // The customer sees the overridden Plan.
    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "agency");
    assert_eq!(b["entitlements"]["limits"]["projects"], 10);
    assert!(has(&b, "client_workspaces"));

    // Announced.
    let changes = changes(&app);
    let (_, c) = changes.last().unwrap();
    assert_eq!(c.reason, ChangeReason::OverrideChanged);
    assert_eq!(c.plan, PlanId::Agency);
    assert_eq!(c.base_plan, PlanId::Free);
    assert_eq!(c.entitlements.limits.projects, Limit::Count(10));
    assert_eq!(c.changed_at, T0 + 60);

    // Audited: who, when, before/after, reason.
    let audit = app.audit(WS).await;
    assert_eq!(audit.len(), 1);
    let e = &audit[0];
    assert_eq!(e.action, "billing.override.set");
    assert_eq!(e.target, "plan");
    assert_eq!(e.actor.id, "user_op");
    assert_eq!(e.actor.email, "op@watchdog.example");
    assert_eq!(e.at, T0 + 60);
    assert_eq!(e.before, json!(null));
    assert_eq!(e.after, json!({"value": "agency", "expires_at": null}));
    assert_eq!(e.reason.as_deref(), Some("Agency pilot"));
}

#[tokio::test]
async fn limit_and_feature_overrides_apply_on_top_of_the_plan() {
    let app = on_trial().await;

    for body in [
        json!({"target": "limit.projects", "value": 25, "reason": "Big rollout"}),
        json!({"target": "limit.integrations", "value": "unlimited", "reason": "Big rollout"}),
        json!({"target": "feature.sso", "value": true, "reason": "Security review"}),
        json!({"target": "feature.outgoing_webhooks", "value": false, "reason": "Abuse"}),
    ] {
        let res = app.set_override(WS, OP, body.clone()).await;
        assert_eq!(res.status, 200, "{body}: {}", res.body);
    }

    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "pro");
    let limits = &b["entitlements"]["limits"];
    assert_eq!(limits["projects"], 25);
    assert_eq!(limits["integrations"], "unlimited");
    assert_eq!(limits["members"], 3, "untouched limits keep the Plan value");
    assert!(has(&b, "sso"));
    assert!(!has(&b, "outgoing_webhooks"));
    assert!(has(&b, "api_access"));

    let (_, last) = changes(&app).pop().unwrap();
    assert_eq!(last.entitlements.limits.projects, Limit::Count(25));
    assert!(last.entitlements.has(Feature::Sso));
    assert!(!last.entitlements.has(Feature::OutgoingWebhooks));
    assert_eq!(app.audit(WS).await.len(), 4);
}

#[tokio::test]
async fn limit_overrides_survive_a_plan_override() {
    let app = on_trial().await;
    app.set_override(
        WS,
        OP,
        json!({"target": "limit.members", "value": 50, "reason": "r"}),
    )
    .await;
    let res = app
        .set_override(
            WS,
            OP,
            json!({"target": "plan", "value": "starter", "reason": "r"}),
        )
        .await;
    assert_eq!(res.body["plan"], "starter");
    assert_eq!(res.body["entitlements"]["limits"]["members"], 50);
    assert_eq!(res.body["entitlements"]["limits"]["projects"], 1);
}

#[tokio::test]
async fn clearing_an_override_restores_the_plan_and_is_audited() {
    let app = on_trial().await;
    app.set_override(
        WS,
        OP,
        json!({"target": "limit.projects", "value": 25, "reason": "Pilot"}),
    )
    .await;
    app.clock.advance(60);

    let res = app
        .set_override(
            WS,
            OP,
            json!({"target": "limit.projects", "value": null, "reason": "Pilot over"}),
        )
        .await;

    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body["overrides"], json!([]));
    assert_eq!(
        app.billing(ANN).await.body["entitlements"]["limits"]["projects"],
        3
    );
    let (_, last) = changes(&app).pop().unwrap();
    assert_eq!(last.entitlements.limits.projects, Limit::Count(3));
    assert_eq!(last.reason, ChangeReason::OverrideChanged);

    let audit = app.audit(WS).await;
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].action, "billing.override.cleared");
    assert_eq!(audit[0].before, json!({"value": 25, "expires_at": null}));
    assert_eq!(audit[0].after, json!(null));
    assert_eq!(audit[0].reason.as_deref(), Some("Pilot over"));
}

#[tokio::test]
async fn clearing_nothing_changes_nothing() {
    let app = on_trial().await;
    let before = changes(&app).len();
    let res = app
        .set_override(
            WS,
            OP,
            json!({"target": "plan", "value": null, "reason": "noop"}),
        )
        .await;
    assert_eq!(res.status, 200);
    assert_eq!(changes(&app).len(), before);
    assert!(app.audit(WS).await.is_empty());
}

#[tokio::test]
async fn every_change_has_its_own_event_id_and_a_later_changed_at() {
    let app = on_trial().await;
    for v in [5, 6, 7] {
        app.set_override(
            WS,
            OP,
            json!({"target": "limit.projects", "value": v, "reason": "r"}),
        )
        .await;
    }
    let changes = changes(&app);
    let ids: HashSet<_> = changes.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(ids.len(), changes.len());
    let times: Vec<_> = changes.iter().map(|(_, c)| c.changed_at).collect();
    assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
    assert_eq!(
        changes.last().unwrap().1.entitlements.limits.projects,
        Limit::Count(7)
    );
}

#[tokio::test]
async fn an_override_expires_on_read_and_the_job_announces_it() {
    let app = on_trial().await;
    let res = app
        .set_override(
            WS,
            OP,
            json!({"target": "plan", "value": "agency", "reason": "Trial extension",
                   "expires_at": T0 + 2 * DAY}),
        )
        .await;
    assert_eq!(res.body["overrides"][0]["expires_at"], T0 + 2 * DAY);
    assert_eq!(app.billing(ANN).await.body["plan"], "agency");

    app.days(3);
    // Expired on read, before any job ran.
    assert_eq!(app.billing(ANN).await.body["plan"], "pro");

    app.run_override_expiry().await;
    app.run_override_expiry().await; // idempotent

    let expired: Vec<_> = changes(&app)
        .into_iter()
        .filter(|(_, c)| c.reason == ChangeReason::OverrideExpired)
        .collect();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].1.plan, PlanId::Pro);
    assert_eq!(expired[0].1.changed_at, T0 + 2 * DAY);
    assert_eq!(app.admin_view(WS, OP).await.body["overrides"], json!([]));

    let audit = app.audit(WS).await;
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].action, "billing.override.expired");
    assert_eq!(audit[0].actor.id, "system");
    assert_eq!(audit[0].after, json!(null));
}

#[tokio::test]
async fn admin_view_shows_plan_and_overrides() {
    let app = on_trial().await;
    app.set_override(
        WS,
        OP,
        json!({"target": "feature.sso", "value": true, "reason": "r"}),
    )
    .await;

    let res = app.admin_view(WS, OP).await;

    assert_eq!(res.status, 200);
    assert_eq!(res.body["workspace_id"], WS);
    assert_eq!(res.body["plan"], "pro");
    assert_eq!(res.body["trial"]["days_left"], 14);
    assert_eq!(res.body["plan_entitlements"]["limits"]["projects"], 3);
    assert!(
        !res.body["plan_entitlements"]["features"]
            .as_array()
            .unwrap()
            .contains(&json!("sso"))
    );
    assert!(has(&res.body, "sso"));
    assert_eq!(res.body["overrides"][0]["target"], "feature.sso");
    assert_eq!(res.body["overrides"][0]["value"], true);
}

#[tokio::test]
async fn bad_input_is_refused_and_nothing_changes() {
    let app = on_trial().await;
    let before = changes(&app).len();
    let cases = [
        (json!({"target": "plan", "value": "pro"}), "reason_required"),
        (
            json!({"target": "plan", "value": "pro", "reason": "  "}),
            "reason_required",
        ),
        (
            json!({"target": "plan", "value": "gold", "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "plan", "value": 3, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "limit.nope", "value": 3, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "limit.projects", "value": -1, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "limit.projects", "value": true, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "feature.sso", "value": 1, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "feature.nope", "value": true, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "nope", "value": true, "reason": "r"}),
            "invalid_override",
        ),
        (
            json!({"target": "plan", "value": "pro", "reason": "r", "expires_at": T0 - 1}),
            "invalid_expiry",
        ),
        (json!({"value": "pro", "reason": "r"}), "invalid_override"),
    ];
    for (body, code) in cases {
        let res = app.set_override(WS, OP, body.clone()).await;
        assert_eq!(res.status, 400, "{body}");
        assert_eq!(res.body["code"], code, "{body}");
    }
    assert_eq!(changes(&app).len(), before);
    assert!(app.audit(WS).await.is_empty());
}

#[tokio::test]
async fn unknown_workspace_is_not_found() {
    let app = app().await;
    assert_eq!(app.admin_view("ws_none", OP).await.status, 404);
    let res = app
        .set_override(
            "ws_none",
            OP,
            json!({"target": "plan", "value": "pro", "reason": "r"}),
        )
        .await;
    assert_eq!(res.status, 404);
    assert_eq!(res.body["code"], "not_found");
}

#[tokio::test]
async fn only_admins_may_override() {
    let app = on_trial().await;
    let body = json!({"target": "plan", "value": "agency", "reason": "r"});
    let uri = format!("/billing/admin/workspaces/{WS}/overrides");

    assert_eq!(
        app.send_json("POST", &uri, None, body.clone()).await.status,
        401
    );
    let res = app.send_json("POST", &uri, Some(ANN), body).await;
    assert_eq!(res.status, 403);
    assert_eq!(res.body["code"], "forbidden");
    assert_eq!(app.admin_view(WS, ANN).await.status, 403);
    assert_eq!(app.billing(ANN).await.body["plan"], "pro");
    assert!(app.audit(WS).await.is_empty());
}
