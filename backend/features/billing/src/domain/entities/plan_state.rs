//! A Workspace's Plan: base Plan (Free until a purchase, ticket 10) plus an
//! optional trial. The effective Plan is the trial Plan while the trial
//! runs. Expiry is computed from the clock on every read, so a late
//! expiry job never grants extra trial days; the job only records the end
//! and announces it.

use shared_entities::entitlements::{ChangeReason, Entitlements, EntitlementsChanged, PlanId};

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
    /// When the effective Plan last changed (Unix seconds).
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
        self.running_trial(now)
            .map(|t| t.plan)
            .unwrap_or(self.base_plan)
    }

    /// The recorded trial has run out at `now` and is not yet closed.
    pub fn trial_overdue(&self, now: i64) -> bool {
        matches!(self.trial, Some(t) if t.ends_at <= now)
    }

    /// Closes an overdue trial: back to the base Plan. `changed_at` is the
    /// trial's end (the fact time), so retries produce the same change.
    pub fn end_trial(&mut self) {
        if let Some(t) = self.trial.take() {
            self.trial_ended_at = Some(t.ends_at);
            self.changed_at = t.ends_at;
            self.last_reason = ChangeReason::TrialEnded;
        }
    }

    pub fn entitlements(&self, now: i64) -> Entitlements {
        entitlements_of(self.effective_plan(now))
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
