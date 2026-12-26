use async_trait::async_trait;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_db::{Db, Error as DbError, Query, Range, Transaction};
use shared_entities::entitlements::{ChangeReason, PlanId};

use crate::data::datasources::db_datasource::{
    MonthlyUsageRow, OVERRIDES_BY_EXPIRY, OVERRIDES_PARTITION, OverrideRow, PlanStateRow,
    SubscriptionRow, TRIALS_BY_END, TRIALS_PARTITION, UsageGaugesRow, WebhookEventRow, plan_key,
};
use crate::domain::entities::overrides::{Admin, Override, OverrideTarget, OverrideValue};
use crate::domain::entities::plan_state::{PlanState, Trial};
use crate::domain::entities::subscription::{Cycle, PaidSubscription, SubscriptionStatus};
use crate::domain::entities::usage::Usage;
use crate::domain::repositories::{
    AuditRecord, AuditedChange, Change, PlanStateRepository, ProcessedEvents, StorageError,
    UsageRepository,
};

/// Retries of a read-modify-write when another write won the race.
const VERSION_RETRIES: usize = 3;

fn storage(e: DbError) -> StorageError {
    StorageError(e.to_string())
}

fn corrupt(what: &str) -> StorageError {
    StorageError(format!("stored {what} is invalid"))
}

fn reason_str(r: ChangeReason) -> &'static str {
    match r {
        ChangeReason::TrialStarted => "trial_started",
        ChangeReason::TrialEnded => "trial_ended",
        ChangeReason::PlanChanged => "plan_changed",
        ChangeReason::OverrideChanged => "override_changed",
        ChangeReason::OverrideExpired => "override_expired",
    }
}

pub fn cycle_str(c: Cycle) -> &'static str {
    match c {
        Cycle::Monthly => "monthly",
        Cycle::Annual => "annual",
    }
}

pub fn status_str(s: SubscriptionStatus) -> &'static str {
    match s {
        SubscriptionStatus::Trialing => "trialing",
        SubscriptionStatus::Active => "active",
        SubscriptionStatus::PastDue => "past_due",
        SubscriptionStatus::Paused => "paused",
        SubscriptionStatus::Canceled => "canceled",
    }
}

fn to_subscription_row(s: &PaidSubscription) -> SubscriptionRow {
    SubscriptionRow {
        id: s.id.clone(),
        customer_id: s.customer_id.clone(),
        plan: s.plan.as_str().to_owned(),
        cycle: cycle_str(s.cycle).to_owned(),
        status: status_str(s.status).to_owned(),
        wabas: s.wabas,
        current_period_ends_at: s.current_period_ends_at,
        cancel_at_period_end: s.cancel_at_period_end,
        event_at_ms: s.event_at_ms,
    }
}

fn to_subscription(r: SubscriptionRow) -> Result<PaidSubscription, StorageError> {
    let cycle = match r.cycle.as_str() {
        "monthly" => Cycle::Monthly,
        "annual" => Cycle::Annual,
        _ => return Err(corrupt("subscription cycle")),
    };
    let status = [
        SubscriptionStatus::Trialing,
        SubscriptionStatus::Active,
        SubscriptionStatus::PastDue,
        SubscriptionStatus::Paused,
        SubscriptionStatus::Canceled,
    ]
    .into_iter()
    .find(|s| status_str(*s) == r.status)
    .ok_or_else(|| corrupt("subscription status"))?;
    Ok(PaidSubscription {
        plan: PlanId::parse(&r.plan).ok_or_else(|| corrupt("subscription plan"))?,
        id: r.id,
        customer_id: r.customer_id,
        cycle,
        status,
        wabas: r.wabas,
        current_period_ends_at: r.current_period_ends_at,
        cancel_at_period_end: r.cancel_at_period_end,
        event_at_ms: r.event_at_ms,
    })
}

fn override_row(o: &Override) -> OverrideRow {
    OverrideRow {
        target: o.target.as_string(),
        value: o.value.to_json(),
        reason: o.reason.clone(),
        set_by_id: o.set_by.id.clone(),
        set_by_email: o.set_by.email.clone(),
        set_at: o.set_at,
        expires_at: o.expires_at,
    }
}

fn to_override(r: OverrideRow) -> Result<Override, StorageError> {
    let target = OverrideTarget::parse(&r.target).ok_or_else(|| corrupt("override target"))?;
    let value = OverrideValue::parse(target, &r.value).ok_or_else(|| corrupt("override value"))?;
    Ok(Override {
        target,
        value,
        reason: r.reason,
        set_by: Admin {
            id: r.set_by_id,
            email: r.set_by_email,
        },
        set_at: r.set_at,
        expires_at: r.expires_at,
    })
}

fn audit_entry(r: AuditRecord) -> AuditEntry {
    let actor = match r.actor {
        Some(a) => Actor::new(a.id, a.email),
        None => Actor::system(),
    };
    AuditEntry::new(
        r.at,
        actor,
        r.action,
        &r.target,
        Some(&r.workspace_id),
        r.before,
        r.after,
        r.reason,
    )
}

fn to_row(s: &PlanState) -> PlanStateRow {
    PlanStateRow {
        overrides: s.overrides.iter().map(override_row).collect(),
        override_expires_at: s.next_override_expiry(),
        workspace_id: s.workspace_id.clone(),
        base_plan: s.base_plan.as_str().to_owned(),
        trial_plan: s.trial.map(|t| t.plan.as_str().to_owned()),
        trial_started_at: s.trial.map(|t| t.started_at),
        trial_ends_at: s.trial.map(|t| t.ends_at),
        trial_ended_at: s.trial_ended_at,
        changed_at: s.changed_at,
        last_reason: reason_str(s.last_reason).to_owned(),
        subscription: s.subscription.as_ref().map(to_subscription_row),
    }
}

fn to_state(r: PlanStateRow) -> Result<PlanState, StorageError> {
    let plan = |id: &str| PlanId::parse(id).ok_or_else(|| corrupt("plan id"));
    let trial = match (r.trial_plan.as_deref(), r.trial_started_at, r.trial_ends_at) {
        (Some(p), Some(started_at), Some(ends_at)) => Some(Trial {
            plan: plan(p)?,
            started_at,
            ends_at,
        }),
        (None, _, None) => None,
        _ => return Err(corrupt("trial")),
    };
    let last_reason = match r.last_reason.as_str() {
        "trial_started" => ChangeReason::TrialStarted,
        "trial_ended" => ChangeReason::TrialEnded,
        "plan_changed" => ChangeReason::PlanChanged,
        "override_changed" => ChangeReason::OverrideChanged,
        "override_expired" => ChangeReason::OverrideExpired,
        _ => return Err(corrupt("change reason")),
    };
    let subscription = r.subscription.map(to_subscription).transpose()?;
    let overrides = r
        .overrides
        .into_iter()
        .map(to_override)
        .collect::<Result<_, _>>()?;
    Ok(PlanState {
        subscription,
        overrides,
        base_plan: plan(&r.base_plan)?,
        workspace_id: r.workspace_id,
        trial,
        trial_ended_at: r.trial_ended_at,
        changed_at: r.changed_at,
        last_reason,
    })
}

pub struct DbPlanStateRepository {
    db: Db,
    audit: AuditLog,
}

impl DbPlanStateRepository {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }
}

#[async_trait]
impl PlanStateRepository for DbPlanStateRepository {
    async fn get(&self, workspace_id: &str) -> Result<Option<PlanState>, StorageError> {
        self.db
            .table::<PlanStateRow>()
            .get(&plan_key(workspace_id))
            .await
            .map_err(storage)?
            .map(to_state)
            .transpose()
    }

    async fn create_if_absent(&self, state: &PlanState) -> Result<(PlanState, bool), StorageError> {
        match self
            .db
            .table::<PlanStateRow>()
            .put_if_absent(&to_row(state))
            .await
        {
            Ok(_) => Ok((state.clone(), true)),
            Err(DbError::ConditionFailed) => self
                .get(&state.workspace_id)
                .await?
                .map(|s| (s, false))
                .ok_or_else(|| StorageError("plan state vanished after create race".to_owned())),
            Err(e) => Err(storage(e)),
        }
    }

    async fn update(
        &self,
        workspace_id: &str,
        change: Change<'_>,
    ) -> Result<Option<PlanState>, StorageError> {
        let table = self.db.table::<PlanStateRow>();
        for _ in 0..VERSION_RETRIES {
            let Some(current) = table
                .get_versioned(&plan_key(workspace_id))
                .await
                .map_err(storage)?
            else {
                return Ok(None);
            };
            let mut state = to_state(current.item)?;
            if !change(&mut state) {
                return Ok(None);
            }
            match table
                .put_if_version(&to_row(&state), &current.version)
                .await
            {
                Ok(_) => return Ok(Some(state)),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StorageError(
            "billing_plan update kept conflicting".to_owned(),
        ))
    }

    async fn overdue_trials(&self, now: i64, limit: usize) -> Result<Vec<PlanState>, StorageError> {
        // Sort keys are `<ends_at:012>#<ws>`: everything below the padded
        // `now + 1` ended at or before `now`.
        let upper = format!("{:012}", now + 1);
        let page = self
            .db
            .table::<PlanStateRow>()
            .query(
                Query::index(TRIALS_BY_END, TRIALS_PARTITION)
                    .range(Range::AtMost(upper))
                    .limit(limit),
            )
            .await
            .map_err(storage)?;
        page.items.into_iter().map(to_state).collect()
    }

    async fn update_audited(
        &self,
        workspace_id: &str,
        change: AuditedChange<'_>,
    ) -> Result<Option<PlanState>, StorageError> {
        let table = self.db.table::<PlanStateRow>();
        for _ in 0..VERSION_RETRIES {
            let Some(current) = table
                .get_versioned(&plan_key(workspace_id))
                .await
                .map_err(storage)?
            else {
                return Ok(None);
            };
            let mut state = to_state(current.item)?;
            let records = change(&mut state);
            if records.is_empty() {
                return Ok(None);
            }
            let tx = records.into_iter().fold(
                Transaction::new().put_if_version(&to_row(&state), &current.version),
                |tx, r| self.audit.stage(tx, &audit_entry(r)),
            );
            match self.db.transact(tx).await {
                Ok(()) => return Ok(Some(state)),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StorageError(
            "billing_plan update kept conflicting".to_owned(),
        ))
    }

    async fn overdue_overrides(
        &self,
        now: i64,
        limit: usize,
    ) -> Result<Vec<PlanState>, StorageError> {
        let upper = format!("{:012}", now + 1);
        let page = self
            .db
            .table::<PlanStateRow>()
            .query(
                Query::index(OVERRIDES_BY_EXPIRY, OVERRIDES_PARTITION)
                    .range(Range::AtMost(upper))
                    .limit(limit),
            )
            .await
            .map_err(storage)?;
        page.items.into_iter().map(to_state).collect()
    }
}

pub struct DbUsageRepository {
    db: Db,
}

impl DbUsageRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl UsageRepository for DbUsageRepository {
    async fn usage(&self, workspace_id: &str, period: &str) -> Result<Usage, StorageError> {
        let gauges = self
            .db
            .table::<UsageGaugesRow>()
            .get(&infra_db::Key::single(workspace_id))
            .await
            .map_err(storage)?;
        let month = self
            .db
            .table::<MonthlyUsageRow>()
            .get(&infra_db::Key::new(workspace_id, period))
            .await
            .map_err(storage)?;
        Ok(Usage {
            period: period.to_owned(),
            wabas: gauges.as_ref().map(|g| g.wabas).unwrap_or(0),
            phone_numbers: gauges.as_ref().map(|g| g.phone_numbers).unwrap_or(0),
            // A Workspace always has its owner.
            members: gauges.as_ref().map(|g| g.members).unwrap_or(1).max(1),
            monitored_spend_usd_micros: month
                .as_ref()
                .map(|m| m.monitored_spend_usd_micros.max(0))
                .unwrap_or(0),
            llm_lints: month
                .as_ref()
                .map(|m| m.llm_lints.max(0) as u64)
                .unwrap_or(0),
        })
    }
}

pub struct DbProcessedEvents {
    db: Db,
}

impl DbProcessedEvents {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl ProcessedEvents for DbProcessedEvents {
    async fn claim(&self, event_id: &str, now: i64) -> Result<bool, StorageError> {
        let row = WebhookEventRow {
            event_id: event_id.to_owned(),
            received_at: now,
        };
        match self.db.table::<WebhookEventRow>().put_if_absent(&row).await {
            Ok(_) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }

    async fn release(&self, event_id: &str) -> Result<(), StorageError> {
        self.db
            .table::<WebhookEventRow>()
            .delete(&infra_db::Key::single(event_id))
            .await
            .map_err(storage)
    }
}
