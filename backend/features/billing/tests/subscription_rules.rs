//! Seam 2: how Subscription snapshots from the provider change a Workspace's
//! Plan (`PlanState::apply_subscription`), including snapshots that arrive
//! out of order or belong to a replaced Subscription.

use billing::domain::entities::plan_state::{Applied, PlanState};
use billing::domain::entities::subscription::{Cycle, PaidSubscription, SubscriptionStatus};
use shared_entities::entitlements::{Limit, PlanId};

/// 2027-01-01T00:00:00Z
const T0: i64 = 1_798_761_600;
const MS: i64 = 1000;

fn sub(id: &str, plan: PlanId, status: SubscriptionStatus, at: i64) -> PaidSubscription {
    PaidSubscription {
        id: id.to_owned(),
        customer_id: "ctm_1".to_owned(),
        plan,
        cycle: Cycle::Monthly,
        status,
        projects: 1,
        current_period_ends_at: None,
        cancel_at_period_end: false,
        event_at_ms: at * MS,
    }
}

use SubscriptionStatus::{Active, Canceled, Paused};

#[test]
fn a_purchase_during_the_trial_ends_it_at_the_payment_time() {
    let mut s = PlanState::new_trial("ws", T0);
    let applied = s.apply_subscription(&sub("sub_1", PlanId::Starter, Active, T0 + 100));
    assert_eq!(applied, Applied::PlanChanged);
    assert_eq!(s.effective_plan(T0 + 100), PlanId::Starter);
    assert_eq!(s.trial, None);
    assert_eq!(s.trial_ended_at, Some(T0 + 100));
    assert_eq!(s.changed_at, T0 + 100);
}

#[test]
fn an_older_snapshot_of_the_same_subscription_is_ignored() {
    let mut s = PlanState::free("ws", T0);
    s.apply_subscription(&sub("sub_1", PlanId::Pro, Canceled, T0 + 50));
    assert_eq!(
        s.apply_subscription(&sub("sub_1", PlanId::Pro, Active, T0 + 10)),
        Applied::Ignored
    );
    assert_eq!(s.base_plan, PlanId::Free);
}

#[test]
fn the_same_snapshot_twice_changes_nothing() {
    let mut s = PlanState::free("ws", T0);
    s.apply_subscription(&sub("sub_1", PlanId::Pro, Active, T0));
    assert_eq!(
        s.apply_subscription(&sub("sub_1", PlanId::Pro, Active, T0 + 5)),
        Applied::Ignored
    );
}

#[test]
fn an_ended_subscription_does_not_override_a_new_live_one() {
    let mut s = PlanState::free("ws", T0);
    s.apply_subscription(&sub("sub_new", PlanId::Agency, Active, T0 + 100));
    // Late cancel of the old Subscription.
    assert_eq!(
        s.apply_subscription(&sub("sub_old", PlanId::Pro, Canceled, T0 + 200)),
        Applied::Ignored
    );
    assert_eq!(s.base_plan, PlanId::Agency);
}

#[test]
fn a_new_subscription_replaces_an_ended_one() {
    let mut s = PlanState::free("ws", T0);
    s.apply_subscription(&sub("sub_old", PlanId::Pro, Canceled, T0 + 100));
    assert_eq!(
        s.apply_subscription(&sub("sub_new", PlanId::Starter, Active, T0 + 50)),
        Applied::PlanChanged
    );
    assert_eq!(s.base_plan, PlanId::Starter);
}

#[test]
fn paused_falls_back_to_free() {
    let mut s = PlanState::free("ws", T0);
    s.apply_subscription(&sub("sub_1", PlanId::Pro, Active, T0));
    assert_eq!(
        s.apply_subscription(&sub("sub_1", PlanId::Pro, Paused, T0 + 10)),
        Applied::PlanChanged
    );
    assert_eq!(s.effective_plan(T0 + 10), PlanId::Free);
}

#[test]
fn agency_project_limit_is_the_number_bought_never_below_the_included_ten() {
    let mut s = PlanState::free("ws", T0);
    let mut agency = sub("sub_1", PlanId::Agency, Active, T0);
    agency.projects = 37;
    s.apply_subscription(&agency);
    assert_eq!(s.entitlements(T0).limits.projects, Limit::Count(37));
    agency.projects = 3;
    agency.event_at_ms += MS;
    s.apply_subscription(&agency);
    assert_eq!(s.entitlements(T0).limits.projects, Limit::Count(10));
}
