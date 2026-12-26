//! A Workspace's Plan: base Plan (Free until a purchase, ticket 10) plus an
//! optional trial and admin overrides. The effective Plan is the Plan
//! override if one is active, else the trial Plan while the trial runs,
//! else the base Plan. Limit/feature overrides apply on top. Expiry (trial
//! and overrides) is computed from the clock on every read, so a late job
//! never grants extra days; the jobs only record the end and announce it.
//!
//! `changed_at` only moves forward (at least +1 s per change), so every
//! change has its own `entitlements.changed` event id and consumers keeping
//! the latest `changed_at` never drop a newer change.

use shared_entities::entitlements::{ChangeReason, Entitlements, EntitlementsChanged, PlanId};

use super::overrides::{Override, OverrideTarget, apply, plan_override};
use super::plan::{DEFAULT_PLAN, TRIAL_DAYS, TRIAL_PLAN, entitlements_of};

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
        }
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

    /// Entitlements of the effective Plan, before limit/feature overrides.
    pub fn plan_entitlements(&self, now: i64) -> Entitlements {
        entitlements_of(self.effective_plan(now))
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
