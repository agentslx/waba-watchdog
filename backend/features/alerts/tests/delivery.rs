//! Seam 2: outbox delivery (`usecases::deliver`): backoff, retries,
//! permanent failures, leases, resolved Alerts, Channel language.

mod common;

use alerts::data::renderer::CatalogRenderer;
use alerts::data::repository_impl::{DbAlerts, DbOutbox};
use alerts::data::settings_repository::{DbPlaybooks, DbThresholds};
use alerts::domain::entities::alert::Alert;
use alerts::domain::entities::channel::Address;
use alerts::domain::entities::delivery::{
    DeliveryStatus, LEASE_SECS, MAX_ATTEMPTS, SendOutcome, next_attempt,
};
use alerts::domain::repositories::{AlertRepository, OutboxRepository};
use alerts::domain::usecases::deliver::{Attempt, DeliverDeps, deliver, deliver_due};
use alerts::domain::usecases::manage_alert::{Action, act};
use alerts::domain::usecases::raise_alert::{RaiseDeps, Raised, raise_reclassification};
use common::*;
use infra_db::Db;
use infra_i18n::Catalog;

struct World {
    alerts: DbAlerts,
    outbox: DbOutbox,
    channels: OwnerOnly,
    thresholds: DbThresholds,
    playbooks: DbPlaybooks,
    renderer: CatalogRenderer,
    sender: ScriptedSender,
    health: CountingHealth,
}

fn world(sender: ScriptedSender) -> World {
    let db = Db::memory();
    World {
        alerts: DbAlerts::new(db.clone()),
        outbox: DbOutbox::new(db.clone()),
        thresholds: DbThresholds::new(db.clone()),
        playbooks: DbPlaybooks::new(db),
        channels: OwnerOnly::new(Some("pt-BR")),
        renderer: CatalogRenderer::new(Catalog::embedded().unwrap()),
        sender,
        health: CountingHealth::default(),
    }
}

impl World {
    fn deps(&self) -> DeliverDeps<'_> {
        DeliverDeps {
            outbox: &self.outbox,
            alerts: &self.alerts,
            channels: &self.channels,
            workspaces: &Utc,
            renderer: &self.renderer,
            sender: &self.sender,
            health: &self.health,
            texts: &self.renderer,
            playbooks: &self.playbooks,
        }
    }

    async fn open(&self) -> Alert {
        let s = impending(3);
        let deps = RaiseDeps {
            alerts: &self.alerts,
            channels: &self.channels,
            thresholds: &self.thresholds,
            playbooks: &self.playbooks,
        };
        match raise_reclassification(&deps, &s.event_id(), &s, T0)
            .await
            .unwrap()
        {
            Raised::Opened { alert, .. } => alert,
            other => panic!("{other:?}"),
        }
    }

    async fn attempt(&self, a: &Alert, now: i64) -> Attempt {
        deliver(&self.deps(), WS, &a.id, "owner-email", now)
            .await
            .unwrap()
    }

    async fn status(&self, a: &Alert) -> alerts::domain::entities::delivery::Delivery {
        self.outbox.of_alert(WS, &a.id).await.unwrap().remove(0)
    }
}

fn retryable() -> SendOutcome {
    SendOutcome::Retryable {
        reason: "ses throttled".into(),
        retry_after: None,
    }
}

#[test]
fn backoff_grows_honors_retry_after_and_gives_up() {
    assert_eq!(next_attempt(1, T0, None), Some(T0 + 60));
    assert_eq!(next_attempt(2, T0, None), Some(T0 + 300));
    assert_eq!(next_attempt(3, T0, None), Some(T0 + 1800));
    // A longer Retry-After wins, a shorter one does not, a huge one is capped.
    assert_eq!(next_attempt(1, T0, Some(600)), Some(T0 + 600));
    assert_eq!(next_attempt(2, T0, Some(5)), Some(T0 + 300));
    assert_eq!(next_attempt(1, T0, Some(86_400)), Some(T0 + 6 * 3600));
    assert_eq!(next_attempt(MAX_ATTEMPTS, T0, None), None);
}

#[tokio::test]
async fn the_owner_gets_the_email_in_their_language() {
    let w = world(ScriptedSender::default());
    let a = w.open().await;
    assert_eq!(w.attempt(&a, T0).await, Attempt::Sent);
    let sent = w.sender.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].0,
        Address::Email {
            to: "owner@acme.example".into()
        }
    );
    assert_eq!(sent[0].1.locale, "pt-BR");
    assert!(sent[0].1.title.contains("order_update"));
    let d = w.status(&a).await;
    assert_eq!(d.status, DeliveryStatus::Delivered);
    assert_eq!(d.attempts, 1);
    assert_eq!(d.delivered_at, Some(T0));
    assert_eq!(d.locale.as_deref(), Some("pt-BR"));
    // Delivered: nothing due, a second run sends nothing.
    assert!(w.outbox.due(T0 + 3600, 10).await.unwrap().is_empty());
    assert_eq!(w.attempt(&a, T0 + 3600).await, Attempt::NotDue);
    assert_eq!(w.sender.sent().len(), 1);
}

#[tokio::test]
async fn a_retryable_failure_is_retried_after_the_backoff() {
    let w = world(ScriptedSender::default().then(retryable()));
    let a = w.open().await;
    assert_eq!(w.attempt(&a, T0).await, Attempt::Retrying { at: T0 + 60 });
    let d = w.status(&a).await;
    assert_eq!(d.status, DeliveryStatus::Pending);
    assert_eq!(d.last_error.as_deref(), Some("ses throttled"));
    // Not due yet.
    let run = deliver_due(&w.deps(), T0 + 30, 10).await.unwrap();
    assert_eq!(run.sent, 0);
    let run = deliver_due(&w.deps(), T0 + 60, 10).await.unwrap();
    assert_eq!(run.sent, 1);
    let d = w.status(&a).await;
    assert_eq!(d.status, DeliveryStatus::Delivered);
    assert_eq!(d.attempts, 2);
    assert_eq!(w.health.count(), 0);
}

#[tokio::test]
async fn it_fails_for_good_after_the_last_attempt_and_counts_in_health() {
    let mut sender = ScriptedSender::default();
    for _ in 0..MAX_ATTEMPTS {
        sender = sender.then(retryable());
    }
    let w = world(sender);
    let a = w.open().await;
    let mut now = T0;
    for _ in 0..MAX_ATTEMPTS - 1 {
        match w.attempt(&a, now).await {
            Attempt::Retrying { at } => now = at,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(w.attempt(&a, now).await, Attempt::Failed);
    let d = w.status(&a).await;
    assert_eq!(d.status, DeliveryStatus::Failed);
    assert_eq!(d.attempts, MAX_ATTEMPTS);
    assert_eq!(w.health.count(), 1);
    assert!(w.outbox.due(now + 86_400, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_permanent_failure_is_not_retried() {
    let w = world(ScriptedSender::default().then(SendOutcome::Permanent {
        reason: "address rejected".into(),
    }));
    let a = w.open().await;
    assert_eq!(w.attempt(&a, T0).await, Attempt::Failed);
    assert_eq!(
        w.status(&a).await.last_error.as_deref(),
        Some("address rejected")
    );
    assert_eq!(w.health.count(), 1);
}

#[tokio::test]
async fn a_missing_recipient_fails_the_delivery() {
    let mut w = world(ScriptedSender::default());
    w.channels.email = None;
    let a = w.open().await;
    assert_eq!(w.attempt(&a, T0).await, Attempt::Failed);
    assert_eq!(
        w.status(&a).await.last_error.as_deref(),
        Some("recipient_missing")
    );
    assert!(w.sender.sent().is_empty());
}

#[tokio::test]
async fn an_alert_resolved_before_sending_is_skipped() {
    let w = world(ScriptedSender::default());
    let a = w.open().await;
    let actor = alerts::domain::entities::alert::Actor {
        user_id: "u1".into(),
        email: "owner@acme.example".into(),
    };
    act(&w.alerts, WS, &a.id, Action::Resolve, &actor, T0)
        .await
        .unwrap();
    assert_eq!(w.attempt(&a, T0).await, Attempt::Skipped);
    assert_eq!(w.status(&a).await.status, DeliveryStatus::Skipped);
    assert!(w.sender.sent().is_empty());
}

#[tokio::test]
async fn a_claimed_attempt_is_not_sent_twice_until_its_lease_ends() {
    let w = world(ScriptedSender::default());
    let a = w.open().await;
    // Another runner claimed it and crashed mid-send: the row sits leased.
    let stored = w
        .outbox
        .get(WS, &a.id, "owner-email")
        .await
        .unwrap()
        .unwrap();
    let mut leased = stored.item.clone();
    leased.next_attempt_at = Some(T0 + LEASE_SECS);
    w.outbox.save(&leased, &stored.rev).await.unwrap();

    assert_eq!(w.attempt(&a, T0 + 1).await, Attempt::NotDue);
    assert!(w.sender.sent().is_empty());
    let run = deliver_due(&w.deps(), T0 + LEASE_SECS, 10).await.unwrap();
    assert_eq!(run.sent, 1);
    let _ = w.alerts.get(WS, &a.id).await.unwrap();
}
