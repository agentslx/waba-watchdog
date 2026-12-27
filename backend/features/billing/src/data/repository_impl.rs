use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use infra_audit::{Actor, AuditEntry, AuditLog};
use infra_db::{Cursor, Db, Error as DbError, Query, Range, Transaction};
use shared_entities::entitlements::{ChangeReason, PlanId};

use shared_entities::regional_band::BandCountries;

use crate::data::datasources::db_datasource::{
    BandCountriesRow, DISCOUNTS_BY_CREATED, DISCOUNTS_PARTITION, DiscountRow, FOUNDING_OFFER_ID,
    FoundingMemberRow, FoundingOfferRow, MonthlyUsageRow, OVERRIDES_BY_EXPIRY, OVERRIDES_PARTITION,
    OverrideRow, PlanStateRow, SubscriptionRow, TRIALS_BY_END, TRIALS_PARTITION, UsageGaugesRow,
    WebhookEventRow, plan_key,
};
use crate::domain::entities::discount::{
    Discount, DiscountRecord, DiscountTerms, DiscountValue, PlanCycle,
};
use crate::domain::entities::founding::{FoundingOffer, SeatClaim};
use crate::domain::entities::overrides::{Admin, Override, OverrideTarget, OverrideValue};
use crate::domain::entities::plan_state::{PlanState, Trial};
use crate::domain::entities::subscription::{Cycle, PaidSubscription, SubscriptionStatus};
use crate::domain::entities::usage::Usage;
use crate::domain::repositories::{
    AuditRecord, AuditedChange, BandCountriesRepository, Change, DiscountPage, DiscountRepository,
    FoundingRepository, PageError, PlanStateRepository, ProcessedEvents, StorageError,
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

fn to_subscription_row(s: &PaidSubscription) -> SubscriptionRow {
    SubscriptionRow {
        id: s.id.clone(),
        customer_id: s.customer_id.clone(),
        plan: s.plan.as_str().to_owned(),
        cycle: s.cycle.as_str().to_owned(),
        status: s.status.as_str().to_owned(),
        wabas: s.wabas,
        current_period_ends_at: s.current_period_ends_at,
        cancel_at_period_end: s.cancel_at_period_end,
        event_at_ms: s.event_at_ms,
    }
}

fn to_subscription(r: SubscriptionRow) -> Result<PaidSubscription, StorageError> {
    let cycle = Cycle::parse(&r.cycle).ok_or_else(|| corrupt("subscription cycle"))?;
    let status =
        SubscriptionStatus::parse(&r.status).ok_or_else(|| corrupt("subscription status"))?;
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
    AuditEntry::new(r.at, actor, r.action, &r.target)
        .workspace(r.workspace_id.as_deref())
        .change(r.before, r.after)
        .reason(r.reason)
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
        last_reason: s.last_reason.as_str().to_owned(),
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
    let last_reason =
        ChangeReason::parse(&r.last_reason).ok_or_else(|| corrupt("change reason"))?;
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

    async fn add_llm_lints(
        &self,
        workspace_id: &str,
        period: &str,
        delta: i64,
        event_id: &str,
        now: i64,
    ) -> Result<bool, StorageError> {
        // Same dedupe table as provider webhooks; the prefix keeps the ids apart.
        let marker = WebhookEventRow {
            event_id: format!("lint:{event_id}"),
            received_at: now,
        };
        let seed = MonthlyUsageRow {
            workspace_id: workspace_id.to_owned(),
            period: period.to_owned(),
            monitored_spend_usd_micros: 0,
            llm_lints: 0,
        };
        let tx = Transaction::new()
            .put_if_absent(&marker)
            .add(&seed, "llm_lints", delta);
        match self.db.transact(tx).await {
            Ok(()) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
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
    async fn is_processed(&self, event_id: &str) -> Result<bool, StorageError> {
        Ok(self
            .db
            .table::<WebhookEventRow>()
            .get(&infra_db::Key::single(event_id))
            .await
            .map_err(storage)?
            .is_some())
    }

    async fn mark_processed(&self, event_id: &str, now: i64) -> Result<(), StorageError> {
        let row = WebhookEventRow {
            event_id: event_id.to_owned(),
            received_at: now,
        };
        match self.db.table::<WebhookEventRow>().put_if_absent(&row).await {
            // A concurrent delivery finished first.
            Ok(_) | Err(DbError::ConditionFailed) => Ok(()),
            Err(e) => Err(storage(e)),
        }
    }
}

fn plan_cycle_str(p: &PlanCycle) -> String {
    format!("{}:{}", p.plan.as_str(), p.cycle.as_str())
}

fn parse_plan_cycle(s: &str) -> Result<PlanCycle, StorageError> {
    let (plan, cycle) = s.split_once(':').ok_or_else(|| corrupt("discount plan"))?;
    Ok(PlanCycle {
        plan: PlanId::parse(plan).ok_or_else(|| corrupt("discount plan"))?,
        cycle: Cycle::parse(cycle).ok_or_else(|| corrupt("discount cycle"))?,
    })
}

fn discount_row(r: &DiscountRecord) -> DiscountRow {
    let d = &r.discount;
    let t = &d.terms;
    let kind = t.value.kind();
    let (percent, amount_cents, currency) = match &t.value {
        DiscountValue::Percent(p) => (Some(*p), None, None),
        DiscountValue::Flat { cents, currency } => (None, Some(*cents), Some(currency.clone())),
    };
    DiscountRow {
        id: d.id.clone(),
        code: t.code.clone(),
        description: t.description.clone(),
        kind: kind.to_owned(),
        percent,
        amount_cents,
        currency,
        plans: t.plans.iter().map(plan_cycle_str).collect(),
        expires_at: t.expires_at,
        usage_limit: t.usage_limit,
        times_used: d.times_used,
        recur: t.recur,
        recurring_intervals: t.recurring_intervals,
        regions_note: t.regions_note.clone(),
        archived: d.archived,
        created_at: d.created_at,
        updated_at: d.updated_at,
        created_by_id: r.created_by.as_ref().map(|a| a.id.clone()),
        created_by_email: r.created_by.as_ref().map(|a| a.email.clone()),
    }
}

fn to_discount_record(r: DiscountRow) -> Result<DiscountRecord, StorageError> {
    let value = match (r.kind.as_str(), r.percent, r.amount_cents, r.currency) {
        (DiscountValue::PERCENTAGE, Some(p), _, _) => DiscountValue::Percent(p),
        (DiscountValue::FLAT, _, Some(cents), Some(currency)) => {
            DiscountValue::Flat { cents, currency }
        }
        _ => return Err(corrupt("discount value")),
    };
    let created_by = match (r.created_by_id, r.created_by_email) {
        (Some(id), Some(email)) => Some(Admin { id, email }),
        _ => None,
    };
    Ok(DiscountRecord {
        discount: Discount {
            id: r.id,
            terms: DiscountTerms {
                code: r.code,
                description: r.description,
                value,
                plans: r
                    .plans
                    .iter()
                    .map(|p| parse_plan_cycle(p))
                    .collect::<Result<_, _>>()?,
                expires_at: r.expires_at,
                usage_limit: r.usage_limit,
                recur: r.recur,
                recurring_intervals: r.recurring_intervals,
                regions_note: r.regions_note,
            },
            archived: r.archived,
            times_used: r.times_used,
            created_at: r.created_at,
            updated_at: r.updated_at,
        },
        created_by,
    })
}

/// Cursors are the tables API cursor, base64url without padding (URL safe,
/// opaque): the same wire form as the workspace directory and audit log.
fn encode_cursor(c: &Cursor) -> String {
    URL_SAFE_NO_PAD.encode(c.as_str())
}

fn decode_cursor(s: &str) -> Result<Cursor, PageError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|_| PageError::InvalidCursor)?;
    String::from_utf8(bytes)
        .map(Cursor::from_string)
        .map_err(|_| PageError::InvalidCursor)
}

pub struct DbDiscountRepository {
    db: Db,
    audit: AuditLog,
}

impl DbDiscountRepository {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }
}

#[async_trait]
impl DiscountRepository for DbDiscountRepository {
    async fn list(&self, limit: usize, cursor: Option<&str>) -> Result<DiscountPage, PageError> {
        let mut q = Query::index(DISCOUNTS_BY_CREATED, DISCOUNTS_PARTITION)
            .reverse()
            .limit(limit);
        if let Some(c) = cursor {
            q = q.after(decode_cursor(c)?);
        }
        let page = self
            .db
            .table::<DiscountRow>()
            .query(q)
            .await
            .map_err(|e| match e {
                // A well-formed cursor of another list or position.
                DbError::Invalid(_) => PageError::InvalidCursor,
                e => PageError::Storage(storage(e)),
            })?;
        Ok(DiscountPage {
            items: page
                .items
                .into_iter()
                .map(to_discount_record)
                .collect::<Result<_, _>>()?,
            next_cursor: page.next.as_ref().map(encode_cursor),
        })
    }

    async fn get(&self, id: &str) -> Result<Option<DiscountRecord>, StorageError> {
        self.db
            .table::<DiscountRow>()
            .get(&infra_db::Key::single(id))
            .await
            .map_err(storage)?
            .map(to_discount_record)
            .transpose()
    }

    async fn save(
        &self,
        record: &DiscountRecord,
        audit: Option<AuditRecord>,
    ) -> Result<(), StorageError> {
        let tx = Transaction::new().put(&discount_row(record));
        let tx = match audit {
            Some(a) => self.audit.stage(tx, &audit_entry(a)),
            None => tx,
        };
        self.db.transact(tx).await.map_err(storage)
    }
}

pub struct DbFoundingRepository {
    db: Db,
    audit: AuditLog,
}

impl DbFoundingRepository {
    pub fn new(db: Db) -> Self {
        Self {
            audit: AuditLog::new(db.clone()),
            db,
        }
    }
}

#[async_trait]
impl FoundingRepository for DbFoundingRepository {
    async fn offer(&self) -> Result<Option<FoundingOffer>, StorageError> {
        Ok(self
            .db
            .table::<FoundingOfferRow>()
            .get(&infra_db::Key::single(FOUNDING_OFFER_ID))
            .await
            .map_err(storage)?
            .map(|r| FoundingOffer {
                discount_id: r.discount_id,
                limit: r.limit,
                claimed: u32::try_from(r.claimed.max(0)).unwrap_or(u32::MAX),
            }))
    }

    async fn set_up(
        &self,
        offer: &FoundingOffer,
        at: i64,
        audit: AuditRecord,
    ) -> Result<bool, StorageError> {
        let row = FoundingOfferRow {
            id: FOUNDING_OFFER_ID.to_owned(),
            discount_id: offer.discount_id.clone(),
            limit: offer.limit,
            claimed: i64::from(offer.claimed),
            set_up_at: at,
        };
        let tx = self
            .audit
            .stage(Transaction::new().put_if_absent(&row), &audit_entry(audit));
        match self.db.transact(tx).await {
            Ok(()) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }

    async fn is_member(&self, workspace_id: &str) -> Result<bool, StorageError> {
        Ok(self
            .db
            .table::<FoundingMemberRow>()
            .get(&infra_db::Key::single(workspace_id))
            .await
            .map_err(storage)?
            .is_some())
    }

    async fn claim(
        &self,
        workspace_id: &str,
        subscription_id: &str,
        at: i64,
    ) -> Result<SeatClaim, StorageError> {
        let member = FoundingMemberRow {
            workspace_id: workspace_id.to_owned(),
            subscription_id: subscription_id.to_owned(),
            claimed_at: at,
        };
        // Seat and count in one transaction, conditional on both: no seat yet
        // for the Workspace, and the counter unchanged since we read it below
        // the limit (optimistic; a concurrent claim makes us re-read). So the
        // counter never goes above the limit and a retry never counts twice.
        for _ in 0..10 {
            let Some(current) = self
                .db
                .table::<FoundingOfferRow>()
                .get_versioned(&infra_db::Key::single(FOUNDING_OFFER_ID))
                .await
                .map_err(storage)?
            else {
                return Ok(SeatClaim::NoOffer);
            };
            if self.is_member(workspace_id).await? {
                return Ok(SeatClaim::AlreadyMember);
            }
            let mut offer = current.item;
            if offer.claimed >= i64::from(offer.limit) {
                return Ok(SeatClaim::Full);
            }
            offer.claimed += 1;
            let tx = Transaction::new()
                .put_if_absent(&member)
                .put_if_version(&offer, &current.version);
            match self.db.transact(tx).await {
                Ok(()) => return Ok(SeatClaim::Claimed),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StorageError(
            "founding seat claim: too much contention".to_owned(),
        ))
    }
}

fn to_band_row(c: &BandCountries) -> BandCountriesRow {
    BandCountriesRow {
        workspace_id: c.workspace_id.clone(),
        countries: c.countries.clone(),
        unknown_numbers: c.unknown_numbers,
        phone_numbers: c.phone_numbers,
        as_of: c.as_of,
    }
}

pub struct DbBandCountriesRepository {
    db: Db,
}

impl DbBandCountriesRepository {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

#[async_trait]
impl BandCountriesRepository for DbBandCountriesRepository {
    async fn get(&self, workspace_id: &str) -> Result<Option<BandCountries>, StorageError> {
        Ok(self
            .db
            .table::<BandCountriesRow>()
            .get(&infra_db::Key::single(workspace_id))
            .await
            .map_err(storage)?
            .map(|r| BandCountries {
                workspace_id: r.workspace_id,
                countries: r.countries,
                unknown_numbers: r.unknown_numbers,
                phone_numbers: r.phone_numbers,
                as_of: r.as_of,
            }))
    }

    async fn save_if_newer(&self, countries: &BandCountries) -> Result<(), StorageError> {
        let table = self.db.table::<BandCountriesRow>();
        let row = to_band_row(countries);
        let key = infra_db::Key::single(&countries.workspace_id);
        for _ in 0..VERSION_RETRIES {
            let result = match table.get_versioned(&key).await.map_err(storage)? {
                Some(current) if current.item.as_of > row.as_of => return Ok(()),
                Some(current) => table.put_if_version(&row, &current.version).await,
                None => table.put_if_absent(&row).await,
            };
            match result {
                Ok(_) => return Ok(()),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(StorageError(
            "band countries: too many concurrent writes".to_owned(),
        ))
    }
}
