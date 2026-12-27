//! A Workspace's Plan: base Plan (Free, or the Plan of a paid
//! Subscription) plus an optional trial and admin overrides. The effective
//! Plan is the Plan override if one is active, else the trial Plan while the
//! trial runs, else the base Plan. Limit/feature overrides apply on top.
//! Expiry (trial and overrides) is computed from the clock on every read, so
//! a late job never grants extra days; the jobs only record the end and
//! announce it.
//!
//! Subscription snapshots come from the payment provider in any order; the
//! newest by provider time wins (see [`PlanState::apply_subscription`]).
//!
//! `changed_at` only moves forward (at least +1 s per change), so every
//! change has its own `entitlements.changed` event id and consumers keeping
//! the latest `changed_at` never drop a newer change.

use shared_entities::entitlements::{
    ChangeReason, Entitlements, EntitlementsChanged, Limit, PlanId,
};

use super::overrides::{Override, OverrideTarget, apply, plan_override};
use super::plan::{
    AGENCY_INCLUDED_PROJECTS, DEFAULT_PLAN, TRIAL_DAYS, TRIAL_PLAN, entitlements_of,
};
use super::subscription::PaidSubscription;

pub const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trial {
    pub plan: PlanId,
    /// Unix seconds.
    pub started_at: i64,
    pub ends_at: i64,
}

impl Trial {
    /// Whole days left, rounded up (0 once ended).
    pub fn days_left(&self, now: i64) -> i64 {
        let left = self.ends_at - now;
        if left <= 0 { 0 } else { (left + DAY - 1) / DAY }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanState {
    pub workspace_id: String,
    pub base_plan: PlanId,
    /// Set while a trial is recorded as running (cleared by the expiry job).
    pub trial: Option<Trial>,
    /// Set once the trial ended.
    pub trial_ended_at: Option<i64>,
    /// Admin overrides, at most one per target (expired ones until the
    /// expiry job removes them).
    pub overrides: Vec<Override>,
    /// When the effective Entitlements last changed (Unix seconds).
    pub changed_at: i64,
    pub last_reason: ChangeReason,
    /// Last Subscription snapshot from the provider (kept after cancel: its
    /// customer opens the portal and buys again).
    pub subscription: Option<PaidSubscription>,
}

/// What a Subscription snapshot did to the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// Older than (or the same as) what is stored, or about a replaced
    /// Subscription: nothing changed.
    Ignored,
    /// Stored; the Entitlements stay the same (e.g. past due, cancel at
    /// period end).
    Recorded,
    /// Stored, and the Plan or Entitlements changed: announce it.
    PlanChanged,
}

impl PlanState {
    /// State of a new Workspace: Pro trial from `created_at` for 14 days.
    pub fn new_trial(workspace_id: &str, created_at: i64) -> Self {
        PlanState {
            workspace_id: workspace_id.to_owned(),
            base_plan: DEFAULT_PLAN,
            trial: Some(Trial {
                plan: TRIAL_PLAN,
                started_at: created_at,
                ends_at: created_at + TRIAL_DAYS * DAY,
            }),
            trial_ended_at: None,
            overrides: Vec::new(),
            changed_at: created_at,
            last_reason: ChangeReason::TrialStarted,
            subscription: None,
        }
    }

    /// State for a Workspace first seen through a payment (no trial).
    pub fn free(workspace_id: &str, now: i64) -> Self {
        PlanState {
            workspace_id: workspace_id.to_owned(),
            base_plan: DEFAULT_PLAN,
            trial: None,
            trial_ended_at: None,
            overrides: Vec::new(),
            changed_at: now,
            last_reason: ChangeReason::PlanChanged,
            subscription: None,
        }
    }

    /// The stored Subscription if it is paying (or past due).
    pub fn live_subscription(&self) -> Option<&PaidSubscription> {
        self.subscription.as_ref().filter(|s| s.grants_access())
    }

    /// Takes a provider snapshot. Rules:
    /// - Same Subscription: only a newer snapshot counts (events arrive out
    ///   of order); an equal time with other facts counts too (later
    ///   arrival wins).
    /// - Another Subscription: it replaces a live one only if it is live
    ///   itself and newer; it always replaces an ended one.
    /// - Paying or past due: base Plan = the Subscription's Plan (past due
    ///   keeps access while the provider retries). Paused or canceled: Free.
    /// - A paid Plan ends a running trial at the payment time.
    pub fn apply_subscription(&mut self, sub: &PaidSubscription) -> Applied {
        if let Some(current) = &self.subscription {
            let newer = sub.event_at_ms >= current.event_at_ms;
            let take = if current.id == sub.id {
                newer && !current.same_as(sub)
            } else {
                !current.grants_access() || (sub.grants_access() && newer)
            };
            if !take {
                return Applied::Ignored;
            }
        }
        let at = sub.event_at_ms.div_euclid(1000);
        let before = (
            self.effective_plan(at),
            self.base_plan,
            self.entitlements(at),
        );
        self.subscription = Some(sub.clone());
        self.base_plan = if sub.grants_access() {
            sub.plan
        } else {
            DEFAULT_PLAN
        };
        if self.base_plan != DEFAULT_PLAN
            && let Some(trial) = self.trial.take()
        {
            self.trial_ended_at = Some(at.min(trial.ends_at));
        }
        let after = (
            self.effective_plan(at),
            self.base_plan,
            self.entitlements(at),
        );
        if before == after {
            return Applied::Recorded;
        }
        self.changed_at = self.next_change_at(at);
        self.last_reason = ChangeReason::PlanChanged;
        Applied::PlanChanged
    }

    /// The trial if it still runs at `now`.
    pub fn running_trial(&self, now: i64) -> Option<Trial> {
        self.trial.filter(|t| t.ends_at > now)
    }

    /// When the trial ended, as of `now` (recorded or overdue).
    pub fn trial_ended_at(&self, now: i64) -> Option<i64> {
        match self.trial {
            Some(t) if t.ends_at <= now => Some(t.ends_at),
            _ => self.trial_ended_at,
        }
    }

    pub fn effective_plan(&self, now: i64) -> PlanId {
        plan_override(&self.overrides, now).unwrap_or_else(|| {
            self.running_trial(now)
                .map(|t| t.plan)
                .unwrap_or(self.base_plan)
        })
    }

    /// The recorded trial has run out at `now` and is not yet closed.
    pub fn trial_overdue(&self, now: i64) -> bool {
        matches!(self.trial, Some(t) if t.ends_at <= now)
    }

    /// `at`, moved after the last change if needed.
    fn next_change_at(&self, at: i64) -> i64 {
        at.max(self.changed_at + 1)
    }

    /// Closes an overdue trial: back to the base Plan. `changed_at` is the
    /// trial's end (the fact time), so retries produce the same change.
    pub fn end_trial(&mut self) {
        if let Some(t) = self.trial.take() {
            self.trial_ended_at = Some(t.ends_at);
            self.changed_at = if t.ends_at > self.changed_at {
                t.ends_at
            } else {
                self.changed_at + 1
            };
            self.last_reason = ChangeReason::TrialEnded;
        }
    }

    /// Entitlements of the effective Plan, before limit/feature overrides;
    /// on a paid Agency Subscription the project limit is the number bought.
    pub fn plan_entitlements(&self, now: i64) -> Entitlements {
        let plan = self.effective_plan(now);
        let mut entitlements = entitlements_of(plan);
        if plan == PlanId::Agency
            && self.running_trial(now).is_none()
            && let Some(s) = self
                .live_subscription()
                .filter(|s| s.plan == PlanId::Agency)
        {
            entitlements.limits.projects =
                Limit::Count(u64::from(s.projects.max(AGENCY_INCLUDED_PROJECTS)));
        }
        entitlements
    }

    pub fn entitlements(&self, now: i64) -> Entitlements {
        apply(self.plan_entitlements(now), &self.overrides, now)
    }

    /// Overrides that apply at `now`.
    pub fn active_overrides(&self, now: i64) -> Vec<Override> {
        self.overrides
            .iter()
            .filter(|o| o.active(now))
            .cloned()
            .collect()
    }

    /// Sets `o` (replacing the one on the same target). Returns the
    /// replaced override.
    pub fn set_override(&mut self, o: Override, now: i64) -> Option<Override> {
        let before = self.take_override(o.target);
        self.overrides.push(o);
        self.changed_at = self.next_change_at(now);
        self.last_reason = ChangeReason::OverrideChanged;
        before
    }

    /// Removes the override on `target`. Returns it, `None` if there was none
    /// (then nothing changed).
    pub fn clear_override(&mut self, target: OverrideTarget, now: i64) -> Option<Override> {
        let before = self.take_override(target)?;
        self.changed_at = self.next_change_at(now);
        self.last_reason = ChangeReason::OverrideChanged;
        Some(before)
    }

    fn take_override(&mut self, target: OverrideTarget) -> Option<Override> {
        let i = self.overrides.iter().position(|o| o.target == target)?;
        Some(self.overrides.remove(i))
    }

    /// Earliest expiry among the recorded overrides.
    pub fn next_override_expiry(&self) -> Option<i64> {
        self.overrides.iter().filter_map(|o| o.expires_at).min()
    }

    /// Removes overrides expired at `now`; returns them. `changed_at` is
    /// the last expiry (the fact time), so retries produce the same change.
    pub fn expire_overrides(&mut self, now: i64) -> Vec<Override> {
        let (expired, kept): (Vec<_>, Vec<_>) =
            self.overrides.drain(..).partition(|o| !o.active(now));
        self.overrides = kept;
        if let Some(at) = expired.iter().filter_map(|o| o.expires_at).max() {
            self.changed_at = self.next_change_at(at);
            self.last_reason = ChangeReason::OverrideExpired;
        }
        expired
    }

    /// Snapshot for `entitlements.changed`, as of the last change.
    pub fn change_event(&self) -> EntitlementsChanged {
        let at = self.changed_at;
        let trial = self.running_trial(at);
        EntitlementsChanged {
            workspace_id: self.workspace_id.clone(),
            plan: self.effective_plan(at),
            base_plan: self.base_plan,
            trial_ends_at: trial.map(|t| t.ends_at),
            reason: self.last_reason,
            entitlements: self.entitlements(at),
            changed_at: at,
        }
    }
}
