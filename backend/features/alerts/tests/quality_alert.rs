//! Seam 2: Quality Rating Alerts from `phone_quality.changed` signals
//! (`usecases::raise_alert::raise_quality`), over the real repositories on
//! an in-memory db: a downgrade opens (or joins, or escalates) the Alert of
//! its Phone Number; a recovery back to where the drop started resolves it
//! (`recovered`).

mod common;

use alerts::data::repository_impl::{DbAlerts, DbOutbox};
use alerts::data::settings_repository::{DbPlaybooks, DbThresholds};
use alerts::domain::entities::alert::Actor;
use alerts::domain::entities::alert::{Alert, AlertKind, AlertState, Resolution, Severity};
use alerts::domain::entities::playbook::{DeepLink, playbook_for};
use alerts::domain::entities::playbook_content::Operator;
use alerts::domain::entities::threshold::ThresholdValue;
use alerts::domain::repositories::{AlertFilter, AlertRepository, OutboxRepository};
use alerts::domain::repositories::{StoredThreshold, ThresholdRepository};
use alerts::domain::usecases::manage_alert::{Action, act};
use alerts::domain::usecases::raise_alert::{RaiseDeps, Raised, raise_quality};
use common::*;
use infra_db::Db;
use shared_entities::phone_quality::{PhoneQualityChanged, QualityChangeKind, QualityRating};

use QualityRating::{Green, Red, Yellow};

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
        channels: OwnerOnly::new(Some("vi")),
        thresholds: DbThresholds::new(db.clone()),
        playbooks: DbPlaybooks::new(db),
    }
}

fn change(
    phone: &str,
    kind: QualityChangeKind,
    from: Option<QualityRating>,
    to: QualityRating,
    revision: u32,
) -> PhoneQualityChanged {
    PhoneQualityChanged {
        workspace_id: WS.into(),
        waba_id: "1001".into(),
        phone_number_id: phone.into(),
        display_phone_number: Some("+1 555-0100".into()),
        verified_name: Some("Acme".into()),
        kind,
        from_rating: from,
        to_rating: to,
        detected_at: T0,
        revision,
        first_seen: false,
    }
}

fn down(from: Option<QualityRating>, to: QualityRating, revision: u32) -> PhoneQualityChanged {
    change("2001", QualityChangeKind::Downgrade, from, to, revision)
}

fn up(from: QualityRating, to: QualityRating, revision: u32) -> PhoneQualityChanged {
    change(
        "2001",
        QualityChangeKind::Recovery,
        Some(from),
        to,
        revision,
    )
}

impl World {
    async fn raise(&self, s: &PhoneQualityChanged, now: i64) -> Raised {
        let deps = RaiseDeps {
            alerts: &self.alerts,
            channels: &self.channels,
            thresholds: &self.thresholds,
            playbooks: &self.playbooks,
        };
        raise_quality(&deps, &s.event_id(), s, now).await.unwrap()
    }

    /// Workspace override of one Alert Threshold.
    async fn set(&self, key: &str, value: ThresholdValue) {
        let v = StoredThreshold {
            key: key.into(),
            value,
            updated_at: T0,
            updated_by: Operator {
                id: "u-1".into(),
                email: "owner@example.com".into(),
            },
            reason: None,
        };
        self.thresholds
            .set_workspace_override(WS, key, Some(&v))
            .await
            .unwrap();
    }

    async fn all(&self) -> Vec<Alert> {
        self.alerts
            .list(WS, &AlertFilter::default(), None, 100)
            .await
            .unwrap()
            .0
    }

    async fn get(&self, id: &str) -> Alert {
        self.alerts.get(WS, id).await.unwrap().unwrap().item
    }
}

fn opened(r: Raised) -> (Alert, usize, Vec<String>) {
    match r {
        Raised::Opened {
            alert,
            deliveries,
            superseded,
        } => (alert, deliveries.len(), superseded),
        other => panic!("expected an opened Alert, got {other:?}"),
    }
}

#[tokio::test]
async fn a_downgrade_opens_a_quality_alert_with_an_owner_email_delivery() {
    let w = world();
    let (alert, deliveries, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    assert_eq!(alert.kind, AlertKind::QualityDowngrade);
    assert_eq!(alert.state, AlertState::Open);
    assert_eq!(alert.signal_id, "phone_quality:ws-1:2001:2");
    assert_eq!(alert.severity(), Severity::Warning);
    let q = alert.quality().expect("quality facts");
    assert_eq!(q.phone.phone_number_id, "2001");
    assert_eq!(q.phone.display_phone_number.as_deref(), Some("+1 555-0100"));
    assert_eq!(q.from_rating, Some(Green));
    assert_eq!(q.to_rating, Yellow);
    assert_eq!(deliveries, 1);
    assert_eq!(w.outbox.of_alert(WS, &alert.id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_drop_to_red_is_critical() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Red, 2), T0).await);
    assert_eq!(alert.severity(), Severity::Critical);
}

#[tokio::test]
async fn the_same_signal_twice_is_one_alert() {
    let w = world();
    let s = down(Some(Green), Yellow, 2);
    opened(w.raise(&s, T0).await);
    assert_eq!(w.raise(&s, T0 + 60).await, Raised::Duplicate);
    assert_eq!(w.all().await.len(), 1);
}

#[tokio::test]
async fn the_same_rating_again_joins_the_active_alert() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    // GREEN -> YELLOW -> UNKNOWN -> YELLOW: Meta says YELLOW again.
    let again = w.raise(&down(Some(Green), Yellow, 4), T0 + 3600).await;
    assert_eq!(
        again,
        Raised::Joined {
            alert_id: alert.id.clone()
        }
    );
    assert_eq!(w.get(&alert.id).await.repeats, 1);
    assert_eq!(w.all().await.len(), 1);
}

#[tokio::test]
async fn a_further_drop_supersedes_and_keeps_where_the_drop_started() {
    let w = world();
    let (first, _, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    let (second, deliveries, superseded) =
        opened(w.raise(&down(Some(Yellow), Red, 3), T0 + 3600).await);
    assert_eq!(superseded, vec![first.id.clone()]);
    assert_eq!(deliveries, 1, "a worse rating is delivered again");
    let q = second.quality().unwrap();
    assert_eq!(q.from_rating, Some(Green), "baseline of the first drop");
    assert_eq!(q.to_rating, Red);
    let old = w.get(&first.id).await;
    assert_eq!(old.state, AlertState::Resolved);
    assert_eq!(old.resolved.unwrap().reason, Resolution::Superseded);
}

#[tokio::test]
async fn a_recovery_to_the_start_resolves_the_alert_as_recovered() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    let r = w.raise(&up(Yellow, Green, 3), T0 + 7200).await;
    assert_eq!(
        r,
        Raised::Resolved {
            alert_id: alert.id.clone()
        }
    );
    let stored = w.get(&alert.id).await;
    assert_eq!(stored.state, AlertState::Resolved);
    let resolved = stored.resolved.unwrap();
    assert_eq!(resolved.reason, Resolution::Recovered);
    assert_eq!(resolved.by, None);
    assert_eq!(resolved.at, T0 + 7200);
    assert_eq!(resolved.recovered_to, Some(Green));
    // The key is free: the next drop is a new Alert.
    let (next, _, superseded) = opened(w.raise(&down(Some(Green), Yellow, 4), T0 + 9000).await);
    assert_ne!(next.id, alert.id);
    assert!(superseded.is_empty());
}

#[tokio::test]
async fn a_partial_recovery_keeps_the_alert_until_the_rating_is_back() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Red, 2), T0).await);
    assert_eq!(
        w.raise(&up(Red, Yellow, 3), T0 + 3600).await,
        Raised::Ignored
    );
    assert_eq!(w.get(&alert.id).await.state, AlertState::Open);
    assert_eq!(
        w.raise(&up(Yellow, Green, 4), T0 + 7200).await,
        Raised::Resolved {
            alert_id: alert.id.clone()
        }
    );
}

#[tokio::test]
async fn a_recovery_without_an_active_alert_does_nothing() {
    let w = world();
    assert_eq!(w.raise(&up(Red, Green, 2), T0).await, Raised::Ignored);
    assert!(w.all().await.is_empty());
}

#[tokio::test]
async fn an_acknowledged_alert_also_resolves_on_recovery() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    let actor = Actor {
        user_id: "u1".into(),
        email: "owner@acme.example".into(),
    };
    act(
        &w.alerts,
        WS,
        &alert.id,
        Action::Acknowledge,
        &actor,
        T0 + 60,
    )
    .await
    .unwrap();
    assert_eq!(
        w.raise(&up(Yellow, Green, 3), T0 + 120).await,
        Raised::Resolved {
            alert_id: alert.id.clone()
        }
    );
    let stored = w.get(&alert.id).await;
    assert_eq!(stored.state, AlertState::Resolved);
    assert!(stored.acknowledged.is_some(), "history kept");
}

#[tokio::test]
async fn a_bad_number_found_at_connect_is_shown_not_delivered_and_resolves_at_green() {
    let w = world();
    let mut s = down(None, Yellow, 1);
    s.first_seen = true;
    let (alert, deliveries, _) = opened(w.raise(&s, T0).await);
    assert!(alert.quality().unwrap().first_seen);
    assert_eq!(deliveries, 0);
    // No known start: the rating must be back at GREEN.
    let mut partial = up(Red, Yellow, 2);
    partial.from_rating = Some(Yellow);
    partial.to_rating = Yellow;
    assert_eq!(w.raise(&partial, T0 + 60).await, Raised::Ignored);
    assert_eq!(
        w.raise(&up(Yellow, Green, 3), T0 + 120).await,
        Raised::Resolved { alert_id: alert.id }
    );
}

#[tokio::test]
async fn each_phone_number_has_its_own_alert() {
    let w = world();
    opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    let other = change("2002", QualityChangeKind::Downgrade, Some(Green), Yellow, 2);
    let (b, _, superseded) = opened(w.raise(&other, T0).await);
    assert!(superseded.is_empty());
    assert_eq!(b.quality().unwrap().phone.phone_number_id, "2002");
    assert_eq!(w.all().await.len(), 2);
}

#[tokio::test]
async fn the_playbook_points_to_the_phone_number() {
    let w = world();
    let (alert, _, _) = opened(w.raise(&down(Some(Green), Red, 2), T0).await);
    let playbook = playbook_for(&alert);
    assert!(playbook.steps.len() >= 3);
    assert_eq!(
        playbook.links(),
        vec![DeepLink::PhoneNumber {
            phone_number_id: "2001".into()
        }]
    );
    assert_eq!(playbook.links()[0].path(), "/settings/#phone-2001");
}

#[tokio::test]
async fn with_min_rating_red_a_yellow_drop_is_shown_not_delivered() {
    let w = world();
    w.set("quality_min_rating", ThresholdValue::Choice("red".into()))
        .await;
    let (_, deliveries, _) = opened(w.raise(&down(Some(Green), Yellow, 2), T0).await);
    assert_eq!(deliveries, 0);
    // The further drop to RED is sent.
    let (_, deliveries, _) = opened(w.raise(&down(Some(Yellow), Red, 3), T0 + 60).await);
    assert_eq!(deliveries, 1);
}

#[tokio::test]
async fn a_workspace_can_ask_for_first_seen_quality_alerts() {
    let w = world();
    w.set("quality_notify_first_seen", ThresholdValue::Bool(true))
        .await;
    let mut s = down(None, Red, 1);
    s.first_seen = true;
    let (_, deliveries, _) = opened(w.raise(&s, T0).await);
    assert_eq!(deliveries, 1);
}

#[tokio::test]
async fn quality_playbooks_list_their_steps_by_variant() {
    use alerts::domain::entities::playbook::{PlaybookVariant, Step};
    for v in [PlaybookVariant::QualityYellow, PlaybookVariant::QualityRed] {
        assert_eq!(v.alert_kind(), AlertKind::QualityDowngrade);
        assert_eq!(PlaybookVariant::parse(v.key()), Some(v));
        assert!(v.steps().contains(&Step::ReviewPhoneNumber));
    }
    assert!(
        !PlaybookVariant::QualityYellow
            .steps()
            .contains(&Step::PauseColdSends)
    );
    assert!(
        PlaybookVariant::QualityRed
            .steps()
            .contains(&Step::PauseColdSends)
    );
}
