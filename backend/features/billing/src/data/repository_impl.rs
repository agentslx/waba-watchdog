use async_trait::async_trait;
use infra_db::{Db, Error as DbError, Query, Range};
use shared_entities::entitlements::{ChangeReason, PlanId};

use crate::data::datasources::db_datasource::{
    MonthlyUsageRow, PlanStateRow, TRIALS_BY_END, TRIALS_PARTITION, UsageGaugesRow, plan_key,
};
use crate::domain::entities::plan_state::{PlanState, Trial};
use crate::domain::entities::usage::Usage;
use crate::domain::repositories::{Change, PlanStateRepository, StorageError, UsageRepository};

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
    }
}

fn to_row(s: &PlanState) -> PlanStateRow {
    PlanStateRow {
        workspace_id: s.workspace_id.clone(),
        base_plan: s.base_plan.as_str().to_owned(),
        trial_plan: s.trial.map(|t| t.plan.as_str().to_owned()),
        trial_started_at: s.trial.map(|t| t.started_at),
        trial_ends_at: s.trial.map(|t| t.ends_at),
        trial_ended_at: s.trial_ended_at,
        changed_at: s.changed_at,
        last_reason: reason_str(s.last_reason).to_owned(),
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
        _ => return Err(corrupt("change reason")),
    };
    Ok(PlanState {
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
}

impl DbPlanStateRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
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
