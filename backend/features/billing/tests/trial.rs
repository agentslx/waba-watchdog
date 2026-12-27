//! Seam 1: every new Workspace gets a 14-day Pro trial without a card and
//! falls back to Free when it ends (fake clock).

mod common;

use common::{ANN, T0, app};
use infra_clock::DAY;
use serde_json::json;
use shared_entities::entitlements::{
    ChangeReason, EntitlementsChanged, Limit, PlanId, VERSION, event_types,
};

const WS: &str = "ws_ann";

fn changes(app: &common::TestApp) -> Vec<(String, EntitlementsChanged)> {
    app.bus
        .published_of(event_types::ENTITLEMENTS_CHANGED)
        .into_iter()
        .map(|e| {
            assert_eq!(e.version, VERSION);
            (e.id.clone(), e.decode().unwrap())
        })
        .collect()
}

#[tokio::test]
async fn new_workspace_is_on_a_14_day_pro_trial() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;

    let res = app.billing(ANN).await;

    assert_eq!(res.status, 200);
    let b = &res.body;
    assert_eq!(b["workspace_id"], WS);
    assert_eq!(b["plan"], "pro");
    assert_eq!(b["base_plan"], "free");
    assert_eq!(
        b["trial"],
        json!({"plan": "pro", "started_at": T0, "ends_at": T0 + 14 * DAY, "days_left": 14})
    );
    assert_eq!(b["trial_ended_at"], json!(null));
    assert_eq!(
        b["entitlements"]["limits"],
        json!({"projects": 3, "integrations": 10, "metered_usage_usd": 10000,
               "history_days": 365, "ai_credits_per_month": 150, "members": 3})
    );
    let features = b["entitlements"]["features"].as_array().unwrap();
    assert!(features.contains(&json!("outgoing_webhooks")));
    assert!(features.contains(&json!("api_access")));
    assert!(!features.contains(&json!("client_workspaces")));
}

#[tokio::test]
async fn trial_counts_from_workspace_creation_not_first_read() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.days(3);

    let b = app.billing(ANN).await.body;

    assert_eq!(b["trial"]["ends_at"], T0 + 14 * DAY);
    assert_eq!(b["trial"]["days_left"], 11);
}

#[tokio::test]
async fn days_left_rounds_up_partial_days() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.clock.set(T0 + 13 * DAY + 60);

    assert_eq!(app.billing(ANN).await.body["trial"]["days_left"], 1);
}

#[tokio::test]
async fn first_read_starts_the_trial_once_and_announces_it() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;

    app.billing(ANN).await;
    app.billing(ANN).await;

    let changes = changes(&app);
    assert_eq!(changes.len(), 1);
    let (_, c) = &changes[0];
    assert_eq!(c.workspace_id, WS);
    assert_eq!(c.reason, ChangeReason::TrialStarted);
    assert_eq!(c.plan, PlanId::Pro);
    assert_eq!(c.base_plan, PlanId::Free);
    assert_eq!(c.trial_ends_at, Some(T0 + 14 * DAY));
    assert_eq!(c.entitlements.limits.projects, Limit::Count(3));
    assert_eq!(c.changed_at, T0);
}

#[tokio::test]
async fn workspace_created_event_starts_the_trial() {
    let app = app().await;

    app.deliver_workspace_created(WS, T0).await;

    let changes = changes(&app);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].1.reason, ChangeReason::TrialStarted);
    app.workspace_of(ANN, WS, T0).await;
    let res = app.billing(ANN).await;
    assert_eq!(res.body["plan"], "pro");
    assert_eq!(res.body["trial"]["ends_at"], T0 + 14 * DAY);
    assert_eq!(
        app.bus.published().len(),
        1,
        "the read does not start a second trial"
    );
}

#[tokio::test]
async fn redelivered_workspace_created_keeps_one_trial_and_a_stable_event_id() {
    let app = app().await;

    app.deliver_workspace_created(WS, T0).await;
    app.days(1);
    app.deliver_workspace_created(WS, T0).await;

    let changes = changes(&app);
    // Re-announced (the first publish may have failed) with the same id,
    // so consumers drop the duplicate.
    assert!(!changes.is_empty());
    assert!(changes.iter().all(|(id, c)| *id == changes[0].0
        && c.trial_ends_at == Some(T0 + 14 * DAY)
        && c.changed_at == T0));
}

#[tokio::test]
async fn event_then_read_is_the_same_trial() {
    let app = app().await;
    app.deliver_workspace_created(WS, T0).await;
    app.workspace_of(ANN, WS, T0).await;
    app.days(2);

    let b = app.billing(ANN).await.body;

    assert_eq!(b["trial"]["started_at"], T0);
    assert_eq!(changes(&app).len(), 1);
}

#[tokio::test]
async fn expired_trial_reads_as_free_even_before_the_job_runs() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.billing(ANN).await;
    app.clock.set(T0 + 14 * DAY);

    let b = app.billing(ANN).await.body;

    assert_eq!(b["plan"], "free");
    assert_eq!(b["trial"], json!(null));
    assert_eq!(b["trial_ended_at"], T0 + 14 * DAY);
    assert_eq!(b["entitlements"]["limits"]["projects"], 1);
}

#[tokio::test]
async fn scheduled_job_ends_expired_trials_and_announces_free() {
    let app = app().await;
    app.workspace_of(ANN, WS, T0).await;
    app.billing(ANN).await;
    app.bus.clear();
    app.days(15);

    app.run_trial_expiry().await;

    let changes = changes(&app);
    assert_eq!(changes.len(), 1);
    let (_, c) = &changes[0];
    assert_eq!(c.reason, ChangeReason::TrialEnded);
    assert_eq!(c.plan, PlanId::Free);
    assert_eq!(c.trial_ends_at, None);
    assert_eq!(c.changed_at, T0 + 14 * DAY);
    assert_eq!(c.entitlements.limits.projects, Limit::Count(1));
    assert!(!c.entitlements.features.is_empty());
    let b = app.billing(ANN).await.body;
    assert_eq!(b["plan"], "free");
    assert_eq!(b["trial_ended_at"], T0 + 14 * DAY);
}

#[tokio::test]
async fn job_is_idempotent() {
    let app = app().await;
    app.deliver_workspace_created(WS, T0).await;
    app.days(14);

    app.run_trial_expiry().await;
    app.run_trial_expiry().await;

    let ended: Vec<_> = changes(&app)
        .into_iter()
        .filter(|(_, c)| c.reason == ChangeReason::TrialEnded)
        .collect();
    assert_eq!(ended.len(), 1);
}

#[tokio::test]
async fn job_leaves_running_trials_alone() {
    let app = app().await;
    app.deliver_workspace_created("ws_old", T0).await;
    app.deliver_workspace_created("ws_new", T0 + 10 * DAY).await;
    app.bus.clear();
    app.days(14);

    app.run_trial_expiry().await;

    let changes = changes(&app);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].1.workspace_id, "ws_old");
    app.workspace_of(ANN, "ws_new", T0 + 10 * DAY).await;
    let res = app.billing(ANN).await;
    assert_eq!(res.body["plan"], "pro");
    assert_eq!(res.body["trial"]["days_left"], 10);
}

#[tokio::test]
async fn job_ends_many_trials_across_pages() {
    let app = app().await;
    for i in 0..60 {
        app.deliver_workspace_created(&format!("ws_{i:02}"), T0 + i)
            .await;
    }
    app.bus.clear();
    app.days(15);

    app.run_trial_expiry().await;

    assert_eq!(changes(&app).len(), 60);
}
