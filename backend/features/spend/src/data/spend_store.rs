//! Per-message billing state, Service monthly counters and daily spend
//! counters (ticket 29) in the single table (ADR-0002), plus the `workspace`
//! read-model adapter.

use async_trait::async_trait;
use chrono::NaiveDate;
use infra_db::{Cursor, Db, Entity, Error as DbError, Key, Query, Transaction};
use serde::{Deserialize, Serialize};
use workspace::directory::Directory;

use crate::domain::entities::message_billing::{
    BILLING_STATE_TTL_DAYS, MessageBilling, Outcome, PricingInfo,
};
use crate::domain::repositories::{
    BreakdownRow, DayAdd, DayTotal, Dimension, RepoError, ServiceAdd, SpendStore, WorkspaceInfo,
    WorkspaceSettingsInfo,
};

const SECONDS_PER_DAY: i64 = 86_400;
/// Retries when another delivery moved a day counter or the state meanwhile.
const WRITE_RETRIES: usize = 8;
/// Largest day range one `day_totals` call walks.
const MAX_DAYS_RANGE: i64 = 400;

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PricingRow {
    pub category: Option<String>,
    pub pricing_type: Option<String>,
    pub subtype: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutcomeRow {
    Priced {
        micros: i64,
        currency: String,
        market: String,
        category: String,
        rate_card_id: String,
    },
    Free {
        market: Option<String>,
    },
    NotBillable,
    Unpriced {
        reason: String,
    },
}

/// Stored per-message billing state (`message_billing`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageBillingRow {
    pub workspace_id: String,
    pub wamid: String,
    pub waba_id: String,
    pub phone_number_id: Option<String>,
    pub recipient_country: Option<String>,
    pub pricing: Option<PricingRow>,
    pub first_seen_at: i64,
    pub outcome: Option<OutcomeRow>,
}

impl Entity for MessageBillingRow {
    const TABLE: &'static str = "message_billing";

    fn key(&self) -> Key {
        Key::new(&self.workspace_id, &self.wamid)
    }

    fn expires_at(&self) -> Option<i64> {
        Some(self.first_seen_at + BILLING_STATE_TTL_DAYS * SECONDS_PER_DAY)
    }
}

fn billing_to_row(workspace_id: &str, billing: &MessageBilling) -> MessageBillingRow {
    MessageBillingRow {
        workspace_id: workspace_id.to_owned(),
        wamid: billing.wamid.clone(),
        waba_id: billing.waba_id.clone(),
        phone_number_id: billing.phone_number_id.clone(),
        recipient_country: billing.recipient_country.clone(),
        pricing: billing.pricing.as_ref().map(|p| PricingRow {
            category: p.category.clone(),
            pricing_type: p.pricing_type.clone(),
            subtype: p.subtype.clone(),
        }),
        first_seen_at: billing.first_seen_at,
        outcome: billing.outcome.as_ref().map(|o| match o {
            Outcome::Priced {
                micros,
                currency,
                market,
                category,
                rate_card_id,
            } => OutcomeRow::Priced {
                micros: *micros,
                currency: currency.clone(),
                market: market.clone(),
                category: category.clone(),
                rate_card_id: rate_card_id.clone(),
            },
            Outcome::Free { market } => OutcomeRow::Free {
                market: market.clone(),
            },
            Outcome::NotBillable => OutcomeRow::NotBillable,
            Outcome::Unpriced { reason } => OutcomeRow::Unpriced {
                reason: reason.clone(),
            },
        }),
    }
}

fn row_to_billing(row: MessageBillingRow) -> MessageBilling {
    MessageBilling {
        wamid: row.wamid,
        waba_id: row.waba_id,
        phone_number_id: row.phone_number_id,
        recipient_country: row.recipient_country,
        pricing: row.pricing.map(|p| PricingInfo {
            category: p.category,
            pricing_type: p.pricing_type,
            subtype: p.subtype,
        }),
        first_seen_at: row.first_seen_at,
        outcome: row.outcome.map(|o| match o {
            OutcomeRow::Priced {
                micros,
                currency,
                market,
                category,
                rate_card_id,
            } => Outcome::Priced {
                micros,
                currency,
                market,
                category,
                rate_card_id,
            },
            OutcomeRow::Free { market } => Outcome::Free { market },
            OutcomeRow::NotBillable => Outcome::NotBillable,
            OutcomeRow::Unpriced { reason } => Outcome::Unpriced { reason },
        }),
    }
}

/// Service messages per Workspace + Phone Number + UTC month (`service_month`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceMonthRow {
    pub workspace_id: String,
    pub phone_number_id: String,
    pub month: String,
    pub count: i64,
}

impl ServiceMonthRow {
    fn key_of(workspace_id: &str, phone_number_id: &str, month: &str) -> Key {
        Key::new(workspace_id, format!("{phone_number_id}#{month}"))
    }
}

impl Entity for ServiceMonthRow {
    const TABLE: &'static str = "service_month";

    fn key(&self) -> Key {
        Self::key_of(&self.workspace_id, &self.phone_number_id, &self.month)
    }
}

/// Daily spend counter (`spend_day`), one row per Workspace, local date,
/// dimension, value and currency. Kept forever (no TTL).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpendDayRow {
    pub workspace_id: String,
    pub local_date: String,
    pub dimension: String,
    pub value: String,
    pub currency: String,
    pub micros: i64,
    pub messages: i64,
    pub free_messages: i64,
    pub unpriced_messages: i64,
}

impl SpendDayRow {
    fn key_of(
        workspace_id: &str,
        local_date: &str,
        dimension: &str,
        value: &str,
        currency: &str,
    ) -> Key {
        Key::new(
            workspace_id,
            format!("{local_date}#{dimension}#{value}#{currency}"),
        )
    }

    fn seed(workspace_id: &str, add: &DayAdd) -> Self {
        Self {
            workspace_id: workspace_id.to_owned(),
            local_date: add.date.clone(),
            dimension: add.dimension.as_str().to_owned(),
            value: add.value.clone(),
            currency: add.currency.clone(),
            micros: 0,
            messages: 0,
            free_messages: 0,
            unpriced_messages: 0,
        }
    }

    fn apply(&mut self, add: &DayAdd) {
        self.micros += add.micros;
        self.messages += add.messages;
        self.free_messages += add.free_messages;
        self.unpriced_messages += add.unpriced_messages;
    }
}

impl Entity for SpendDayRow {
    const TABLE: &'static str = "spend_day";

    fn key(&self) -> Key {
        Self::key_of(
            &self.workspace_id,
            &self.local_date,
            &self.dimension,
            &self.value,
            &self.currency,
        )
    }
}

#[derive(Clone)]
pub struct DbSpendStore {
    db: Db,
}

impl DbSpendStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn query_all_days(
        &self,
        partition: &str,
        prefix: &str,
    ) -> Result<Vec<SpendDayRow>, RepoError> {
        let table = self.db.table::<SpendDayRow>();
        let mut out = Vec::new();
        let mut after: Option<Cursor> = None;
        loop {
            let mut q = Query::partition(partition).prefix(prefix).limit(100);
            if let Some(cursor) = after.take() {
                q = q.after(cursor);
            }
            let page = table.query(q).await.map_err(storage)?;
            out.extend(page.items);
            match page.next {
                Some(cursor) => after = Some(cursor),
                None => return Ok(out),
            }
        }
    }
}

#[async_trait]
impl SpendStore for DbSpendStore {
    async fn message(
        &self,
        workspace_id: &str,
        wamid: &str,
    ) -> Result<Option<MessageBilling>, RepoError> {
        let row = self
            .db
            .table::<MessageBillingRow>()
            .get(&Key::new(workspace_id, wamid))
            .await
            .map_err(storage)?;
        Ok(row.map(row_to_billing))
    }

    async fn remember(
        &self,
        workspace_id: &str,
        billing: &MessageBilling,
    ) -> Result<bool, RepoError> {
        let table = self.db.table::<MessageBillingRow>();
        let row = billing_to_row(workspace_id, billing);
        let key = row.key();
        let current = table.get_versioned(&key).await.map_err(storage)?;
        let written = match current {
            Some(versioned) if versioned.item.outcome.is_some() => return Ok(false),
            Some(versioned) => table.put_if_version(&row, &versioned.version).await,
            None => table.put_if_absent(&row).await,
        };
        match written {
            Ok(_) => Ok(true),
            Err(DbError::ConditionFailed) => Ok(false),
            Err(e) => Err(storage(e)),
        }
    }

    async fn apply_billing(
        &self,
        workspace_id: &str,
        billing: &MessageBilling,
        service: Option<&ServiceAdd>,
        day_adds: &[DayAdd],
    ) -> Result<bool, RepoError> {
        let state_table = self.db.table::<MessageBillingRow>();
        let day_table = self.db.table::<SpendDayRow>();
        let state_row = billing_to_row(workspace_id, billing);
        let state_key = state_row.key();

        for _ in 0..WRITE_RETRIES {
            let state = state_table
                .get_versioned(&state_key)
                .await
                .map_err(storage)?;
            if state.as_ref().is_some_and(|s| s.item.outcome.is_some()) {
                return Ok(false);
            }
            let tx = match &state {
                Some(versioned) => {
                    Transaction::new().put_if_version(&state_row, &versioned.version)
                }
                None => Transaction::new().put_if_absent(&state_row),
            };
            let tx = match service {
                Some(s) => {
                    let seed = ServiceMonthRow {
                        workspace_id: workspace_id.to_owned(),
                        phone_number_id: s.phone_number_id.clone(),
                        month: s.month.clone(),
                        count: 0,
                    };
                    tx.add(&seed, "count", 1)
                }
                None => tx,
            };

            let mut tx = Some(tx);
            for add in day_adds {
                let seed = SpendDayRow::seed(workspace_id, add);
                let key = seed.key();
                let current = day_table.get_versioned(&key).await.map_err(storage)?;
                tx = match (&current, tx.take()) {
                    (Some(versioned), Some(tx)) => {
                        let mut next = versioned.item.clone();
                        next.apply(add);
                        Some(tx.put_if_version(&next, &versioned.version))
                    }
                    (None, Some(tx)) => {
                        let mut next = seed;
                        next.apply(add);
                        Some(tx.put_if_absent(&next))
                    }
                    (_, None) => None,
                };
            }
            let tx = tx.expect("transaction is built");
            match self.db.transact(tx).await {
                Ok(()) => return Ok(true),
                Err(DbError::ConditionFailed) => continue,
                Err(e) => return Err(storage(e)),
            }
        }
        Err(RepoError::Storage(
            "spend counters kept changing concurrently".into(),
        ))
    }

    async fn service_count(
        &self,
        workspace_id: &str,
        phone_number_id: &str,
        month: &str,
    ) -> Result<u64, RepoError> {
        let row = self
            .db
            .table::<ServiceMonthRow>()
            .get(&ServiceMonthRow::key_of(
                workspace_id,
                phone_number_id,
                month,
            ))
            .await
            .map_err(storage)?;
        Ok(row.map_or(0, |r| r.count.max(0) as u64))
    }

    async fn day_totals(
        &self,
        workspace_id: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<DayTotal>, RepoError> {
        let parse = |s: &str| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| RepoError::Storage(format!("invalid day {s}")))
        };
        let mut date = parse(from)?;
        let end = parse(to)?;
        let mut out = Vec::new();
        let mut walked = 0;
        while date <= end && walked < MAX_DAYS_RANGE {
            let day = date.format("%Y-%m-%d").to_string();
            let prefix = format!("{day}#total#");
            for row in self.query_all_days(workspace_id, &prefix).await? {
                out.push(DayTotal {
                    date: row.local_date,
                    currency: row.currency,
                    micros: row.micros,
                    messages: row.messages,
                    free_messages: row.free_messages,
                    unpriced_messages: row.unpriced_messages,
                });
            }
            date = date.succ_opt().unwrap_or(end + chrono::Days::new(1));
            walked += 1;
        }
        if walked >= MAX_DAYS_RANGE && date <= end {
            return Err(RepoError::Storage("day range too large".into()));
        }
        Ok(out)
    }

    async fn breakdown(
        &self,
        workspace_id: &str,
        date: &str,
        dimension: Dimension,
    ) -> Result<Vec<BreakdownRow>, RepoError> {
        let prefix = format!("{date}#{}#", dimension.as_str());
        let rows = self.query_all_days(workspace_id, &prefix).await?;
        Ok(rows
            .into_iter()
            .map(|row| BreakdownRow {
                value: row.value,
                currency: row.currency,
                micros: row.micros,
                messages: row.messages,
                free_messages: row.free_messages,
                unpriced_messages: row.unpriced_messages,
            })
            .collect())
    }
}

/// Workspace settings and caller's Workspace from the `workspace` read model.
#[derive(Clone)]
pub struct DirectoryInfo {
    directory: Directory,
}

impl DirectoryInfo {
    pub fn new(db: Db) -> Self {
        Self {
            directory: Directory::new(db),
        }
    }
}

#[async_trait]
impl WorkspaceInfo for DirectoryInfo {
    async fn settings_of(
        &self,
        workspace_id: &str,
    ) -> Result<Option<WorkspaceSettingsInfo>, RepoError> {
        let workspace = self
            .directory
            .workspace(workspace_id)
            .await
            .map_err(storage)?;
        Ok(workspace.map(|w| WorkspaceSettingsInfo {
            timezone: w.timezone,
            currency: w.currency,
        }))
    }

    async fn workspace_of(&self, user_id: &str) -> Result<Option<String>, RepoError> {
        let members = self.directory.memberships(user_id).await.map_err(storage)?;
        Ok(members.into_iter().next().map(|m| m.workspace_id))
    }
}
