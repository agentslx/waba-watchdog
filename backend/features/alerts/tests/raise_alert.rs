//! Seam 2: Alert creation and dedupe from Reclassification signals
//! (`usecases::raise_alert`), over the real repositories on an in-memory db.

mod common;

use alerts::data::repository_impl::{DbAlerts, DbOutbox};
use alerts::data::settings_repository::{DbPlaybooks, DbThresholds};
use alerts::domain::entities::alert::{AlertKind, AlertState, Resolution};
use alerts::domain::entities::delivery::DeliveryStatus;
use alerts::domain::repositories::{AlertFilter, AlertRepository, OutboxRepository};
use alerts::domain::usecases::raise_alert::{RaiseDeps, Raised, raise_reclassification};
use common::*;
use infra_db::Db;
use shared_entities::reclassification::{ReclassificationDetected, ReclassificationKind};

struct World {
    alerts: DbAlerts,
    outbox: DbOutbox,
    channels: OwnerOnly,
    thresholds: DbThresholds,
    playbooks: DbPlaybooks,
}

fn world() -> World {
    let db = Db::memory();
    World {
        alerts: DbAlerts::new(db.clone()),
        outbox: DbOutbox::new(db.clone()),
        thresholds: DbThresholds::new(db.clone()),
        playbooks: DbPlaybooks::new(db),
        channels: OwnerOnly::new(Some("vi")),
    }
}

impl World {
    async fn raise(&self, s: &ReclassificationDetected, now: i64) -> Raised {
        let deps = RaiseDeps {
            alerts: &self.alerts,
            channels: &self.channels,
            thresholds: &self.thresholds,
            playbooks: &self.playbooks,
        };
        raise_reclassification(&deps, &s.event_id(), s, now)
            .await
            .unwrap()
    }

    async fn all(&self) -> Vec<alerts::domain::entities::alert::Alert> {
        self.alerts
            .list(WS, &AlertFilter::default(), None, 100)
            .await
            .unwrap()
            .0
    }
}

fn opened(r: Raised) -> alerts::domain::entities::alert::Alert {
    match r {
        Raised::Opened { alert, .. } => alert,
        other => panic!("expected an opened Alert, got {other:?}"),
    }
}

#[tokio::test]
async fn an_impending_reclassification_opens_an_alert_with_an_owner_email_delivery() {
    let w = world();
    let alert = opened(w.raise(&impending(3), T0).await);
    assert_eq!(alert.kind, AlertKind::ReclassificationImpending);
    assert_eq!(alert.state, AlertState::Open);
    assert_eq!(alert.workspace_id, WS);
    assert_eq!(alert.signal_id, "reclassification:ws-1:3001:3:impending");
    let r = alert.reclassification().unwrap();
    assert_eq!(r.template.template_id, "3001");
    assert_eq!(r.template.name, "order_update");
    assert_eq!(r.from_category.as_deref(), Some("UTILITY"));
    assert_eq!(r.to_category, "MARKETING");

    let stored = w.alerts.get(WS, &alert.id).await.unwrap().unwrap().item;
    assert_eq!(stored, alert);
    let deliveries = w.outbox.of_alert(WS, &alert.id).await.unwrap();
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].channel_id, "owner-email");
    assert_eq!(deliveries[0].status, DeliveryStatus::Pending);
    assert!(deliveries[0].is_due(T0));
    assert_eq!(w.outbox.due(T0, 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_same_signal_twice_is_dropped() {
    let w = world();
    opened(w.raise(&impending(3), T0).await);
    assert!(matches!(
        w.raise(&impending(3), T0 + 60).await,
        Raised::Duplicate
    ));
    assert_eq!(w.all().await.len(), 1);
    assert_eq!(w.outbox.due(T0 + 60, 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_new_signal_about_the_same_fact_joins_the_active_alert() {
    let w = world();
    let first = opened(w.raise(&impending(3), T0).await);
    // Later revision (e.g. content changed), still Impending to Marketing.
    match w.raise(&impending(4), T0 + 3600).await {
        Raised::Joined { alert_id } => assert_eq!(alert_id, first.id),
        other => panic!("expected a join, got {other:?}"),
    }
    let all = w.all().await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].repeats, 1);
    // No second email.
    assert_eq!(w.outbox.of_alert(WS, &first.id).await.unwrap().len(), 1);
    // The joined signal is recorded: its redelivery is a duplicate.
    assert!(matches!(
        w.raise(&impending(4), T0 + 7200).await,
        Raised::Duplicate
    ));
}

#[tokio::test]
async fn after_the_alert_is_resolved_a_new_signal_opens_a_new_one() {
    let w = world();
    let first = opened(w.raise(&impending(3), T0).await);
    let stored = w.alerts.get(WS, &first.id).await.unwrap().unwrap();
    let mut resolved = stored.item.clone();
    resolved.state = AlertState::Resolved;
    resolved.resolved = Some(alerts::domain::entities::alert::Resolved {
        by: None,
        at: T0 + 10,
        reason: Resolution::ByUser,
        superseded_by: None,
        recovered_to: None,
    });
    w.alerts.update(&resolved, &stored.rev).await.unwrap();

    let second = opened(w.raise(&impending(5), T0 + 100).await);
    assert_ne!(second.id, first.id);
    assert_eq!(w.all().await.len(), 2);
}

#[tokio::test]
async fn an_applied_reclassification_supersedes_the_impending_alert() {
    let w = world();
    let impending_alert = opened(w.raise(&impending(3), T0).await);
    let applied_alert = match w.raise(&applied(4), T0 + 86_400).await {
        Raised::Opened {
            alert, superseded, ..
        } => {
            assert_eq!(superseded, vec![impending_alert.id.clone()]);
            alert
        }
        other => panic!("expected an opened Alert, got {other:?}"),
    };
    assert_eq!(applied_alert.kind, AlertKind::ReclassificationApplied);
    let old = w
        .alerts
        .get(WS, &impending_alert.id)
        .await
        .unwrap()
        .unwrap()
        .item;
    assert_eq!(old.state, AlertState::Resolved);
    let r = old.resolved.unwrap();
    assert_eq!(r.reason, Resolution::Superseded);
    assert_eq!(r.by, None);
    assert_eq!(r.superseded_by.as_deref(), Some(applied_alert.id.as_str()));
    // Newest first.
    let ids: Vec<String> = w.all().await.into_iter().map(|a| a.id).collect();
    assert_eq!(ids, vec![applied_alert.id, impending_alert.id]);
}

#[tokio::test]
async fn an_impending_move_to_another_category_replaces_the_active_one() {
    let w = world();
    let first = opened(w.raise(&impending(3), T0).await);
    let other = signal(ReclassificationKind::Impending, "AUTHENTICATION", 4);
    let second = opened(w.raise(&other, T0 + 60).await);
    let old = w.alerts.get(WS, &first.id).await.unwrap().unwrap().item;
    assert_eq!(old.state, AlertState::Resolved);
    assert_eq!(
        old.resolved.unwrap().superseded_by.as_deref(),
        Some(second.id.as_str())
    );
}

#[tokio::test]
async fn a_reclassification_found_on_the_first_read_is_shown_but_not_delivered() {
    let w = world();
    let mut s = applied(1);
    s.first_seen = true;
    let alert = match w.raise(&s, T0).await {
        Raised::Opened {
            alert, deliveries, ..
        } => {
            assert!(deliveries.is_empty());
            alert
        }
        other => panic!("expected an opened Alert, got {other:?}"),
    };
    assert!(w.outbox.of_alert(WS, &alert.id).await.unwrap().is_empty());
    assert_eq!(w.all().await.len(), 1);
}

#[tokio::test]
async fn alerts_stay_in_their_workspace_and_filter_by_state_and_type() {
    let w = world();
    let a = opened(w.raise(&impending(3), T0).await);
    let mut other_template = applied(1);
    other_template.template_id = "3002".into();
    let b = opened(w.raise(&other_template, T0 + 1).await);

    let none = w
        .alerts
        .list("ws-2", &AlertFilter::default(), None, 10)
        .await
        .unwrap()
        .0;
    assert!(none.is_empty());

    let open = AlertFilter {
        state: Some(AlertState::Open),
        kind: None,
    };
    assert_eq!(w.alerts.list(WS, &open, None, 10).await.unwrap().0.len(), 2);
    let applied_only = AlertFilter {
        state: None,
        kind: Some(AlertKind::ReclassificationApplied),
    };
    let ids: Vec<String> = w
        .alerts
        .list(WS, &applied_only, None, 10)
        .await
        .unwrap()
        .0
        .into_iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(ids, vec![b.id.clone()]);

    // Paging: one per page, newest first, no repeats.
    let (page1, next) = w
        .alerts
        .list(WS, &AlertFilter::default(), None, 1)
        .await
        .unwrap();
    assert_eq!(page1[0].id, b.id);
    let (page2, _) = w
        .alerts
        .list(WS, &AlertFilter::default(), next.as_deref(), 1)
        .await
        .unwrap();
    assert_eq!(page2[0].id, a.id);
}
