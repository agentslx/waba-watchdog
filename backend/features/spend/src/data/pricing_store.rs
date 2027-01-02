//! Coverage Watermark marks (`coverage_watermark`, kind
//! `pricing_analytics`) and Meta-Reported Spend day rows
//! (`meta_reported_spend`) over the tables API. Writes are applied in one
//! transaction with the watermark (at-most-once per covered window).

use async_trait::async_trait;
use infra_db::{Cursor, Db, Entity, Error as DbError, Key, Query, Transaction};
use serde::{Deserialize, Serialize};

use crate::data::spend_store::SpendDayRow;
use crate::domain::entities::meta_spend::{MetaBreakdown, MetaReportedDay};
use crate::domain::repositories::{DayAdd, MetaBreakdownAdd, MetaDayAdd, PricingStore, RepoError};

const POLL_WRITER: &str = "poll";
const WRITE_RETRIES: usize = 8;

fn storage(e: impl std::fmt::Display) -> RepoError {
    RepoError::Storage(e.to_string())
}

/// One writer's Coverage Watermark mark for a (WABA, data kind). Mirrors
/// ingest's `coverage_watermark` row contract: key `(waba_id,
/// "<kind>#<writer>")`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingWatermarkRow {
    pub waba_id: String,
    pub kind: String,
    pub writer: String,
    pub source: String,
    pub at: i64,
    #[serde(default)]
    pub last_event_at: Option<i64>,
}

impl PricingWatermarkRow {
    pub fn key_of(waba_id: &str, kind: &str, writer: &str) -> Key {
        Key::new(waba_id, format!("{kind}#{writer}"))
    }
}

impl Entity for PricingWatermarkRow {
    const TABLE: &'static str = "coverage_watermark";

    fn key(&self) -> Key {
        Self::key_of(&self.waba_id, &self.kind, &self.writer)
    }
}

/// One Market and Category slice of a Meta-Reported Spend day (ticket 39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaBreakdownRow {
    pub market: String,
    pub category: String,
    pub volume: i64,
    #[serde(default)]
    pub cost_micros: i64,
    #[serde(default)]
    pub cost_returned: bool,
}

impl MetaBreakdownRow {
    fn from_add(add: &MetaBreakdownAdd) -> Self {
        Self {
            market: add.market.clone(),
            category: add.category.clone(),
            volume: add.volume,
            cost_micros: add.cost_micros,
            cost_returned: add.cost_returned,
        }
    }
}

/// Merges new slices by exact market and category strings. A Market renamed
/// between polls keeps one slice under each spelling (no rename merge).
fn merge_breakdown(target: &mut Vec<MetaBreakdownRow>, adds: &[MetaBreakdownAdd]) {
    for add in adds {
        if let Some(existing) = target
            .iter_mut()
            .find(|r| r.market == add.market && r.category == add.category)
        {
            existing.volume += add.volume;
            if add.cost_returned {
                existing.cost_micros += add.cost_micros;
                existing.cost_returned = true;
            }
        } else {
            target.push(MetaBreakdownRow::from_add(add));
        }
    }
}

/// Meta-Reported Spend of one WABA for one Workspace local date and
/// currency. Kept forever (no TTL).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaReportedDayRow {
    pub workspace_id: String,
    pub date: String,
    pub waba_id: String,
    pub currency: String,
    pub volume: i64,
    pub cost_micros: i64,
    pub cost_returned: bool,
    pub updated_at: i64,
    /// Market and Category split of the day. Empty for rows written before
    /// the split existed.
    #[serde(default)]
    pub breakdown: Vec<MetaBreakdownRow>,
}

impl MetaReportedDayRow {
    pub fn key_of(workspace_id: &str, date: &str, waba_id: &str, currency: &str) -> Key {
        Key::new(workspace_id, format!("{date}#{waba_id}#{currency}"))
    }
}

impl Entity for MetaReportedDayRow {
    const TABLE: &'static str = "meta_reported_spend";

    fn key(&self) -> Key {
        Self::key_of(
            &self.workspace_id,
            &self.date,
            &self.waba_id,
            &self.currency,
        )
    }
}

#[derive(Clone)]
pub struct DbPricingStore {
    db: Db,
}

impl DbPricingStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn rows(&self, query: Query) -> Result<Vec<MetaReportedDayRow>, RepoError> {
        let table = self.db.table::<MetaReportedDayRow>();
        let mut out = Vec::new();
        let mut after: Option<Cursor> = None;
        loop {
            let mut q = query.clone().limit(100);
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

fn day_row(workspace_id: &str, add: &DayAdd) -> SpendDayRow {
    let mut row = SpendDayRow {
        workspace_id: workspace_id.to_owned(),
        local_date: add.date.clone(),
        dimension: add.dimension.as_str().to_owned(),
        value: add.value.clone(),
        currency: add.currency.clone(),
        micros: 0,
        messages: 0,
        free_messages: 0,
        unpriced_messages: 0,
    };
    apply_day(&mut row, add);
    row
}

fn apply_day(row: &mut SpendDayRow, add: &DayAdd) {
    row.micros += add.micros;
    row.messages += add.messages;
    row.free_messages += add.free_messages;
    row.unpriced_messages += add.unpriced_messages;
}

fn day_key(workspace_id: &str, add: &DayAdd) -> Key {
    SpendDayRow::key_of(
        workspace_id,
        &add.date,
        add.dimension.as_str(),
        &add.value,
        &add.currency,
    )
}

#[async_trait]
impl PricingStore for DbPricingStore {
    async fn covered_until(&self, waba_id: &str, kind: &str) -> Result<Option<i64>, RepoError> {
        let row = self
            .db
            .table::<PricingWatermarkRow>()
            .get(&PricingWatermarkRow::key_of(waba_id, kind, POLL_WRITER))
            .await
            .map_err(storage)?;
        Ok(row.map(|r| r.at))
    }

    async fn apply_poll(
        &self,
        workspace_id: &str,
        waba_id: &str,
        kind: &str,
        through: i64,
        meta_days: &[MetaDayAdd],
        day_adds: &[DayAdd],
    ) -> Result<bool, RepoError> {
        let writes = 1 + meta_days.len() + day_adds.len();
        if writes > infra_db::MAX_TRANSACTION_ITEMS {
            return Err(RepoError::Storage(format!(
                "pricing poll needs {writes} writes, max {}",
                infra_db::MAX_TRANSACTION_ITEMS
            )));
        }
        let marks = self.db.table::<PricingWatermarkRow>();
        let meta_table = self.db.table::<MetaReportedDayRow>();
        let day_table = self.db.table::<SpendDayRow>();
        let mark_key = PricingWatermarkRow::key_of(waba_id, kind, POLL_WRITER);
        let next_mark = PricingWatermarkRow {
            waba_id: waba_id.to_owned(),
            kind: kind.to_owned(),
            writer: POLL_WRITER.to_owned(),
            source: "polling".to_owned(),
            at: through,
            last_event_at: None,
        };

        for _ in 0..WRITE_RETRIES {
            let current = marks.get_versioned(&mark_key).await.map_err(storage)?;
            if current.as_ref().is_some_and(|v| v.item.at >= through) {
                return Ok(false);
            }
            let mut tx = Some(match &current {
                Some(versioned) => {
                    Transaction::new().put_if_version(&next_mark, &versioned.version)
                }
                None => Transaction::new().put_if_absent(&next_mark),
            });

            for add in meta_days {
                let key =
                    MetaReportedDayRow::key_of(workspace_id, &add.date, waba_id, &add.currency);
                let existing = meta_table.get_versioned(&key).await.map_err(storage)?;
                tx = match (existing, tx.take()) {
                    (Some(versioned), Some(tx)) => {
                        let mut next = versioned.item.clone();
                        next.volume += add.volume;
                        if add.cost_returned {
                            next.cost_micros += add.cost_micros;
                            next.cost_returned = true;
                        }
                        next.updated_at = next.updated_at.max(through);
                        merge_breakdown(&mut next.breakdown, &add.breakdown);
                        Some(tx.put_if_version(&next, &versioned.version))
                    }
                    (None, Some(tx)) => Some(
                        tx.put_if_absent(&MetaReportedDayRow {
                            workspace_id: workspace_id.to_owned(),
                            date: add.date.clone(),
                            waba_id: waba_id.to_owned(),
                            currency: add.currency.clone(),
                            volume: add.volume,
                            cost_micros: add.cost_micros,
                            cost_returned: add.cost_returned,
                            updated_at: through,
                            breakdown: add
                                .breakdown
                                .iter()
                                .map(MetaBreakdownRow::from_add)
                                .collect(),
                        }),
                    ),
                    (_, None) => None,
                };
            }

            for add in day_adds {
                let key = day_key(workspace_id, add);
                let existing = day_table.get_versioned(&key).await.map_err(storage)?;
                tx = match (existing, tx.take()) {
                    (Some(versioned), Some(tx)) => {
                        let mut next = versioned.item.clone();
                        apply_day(&mut next, add);
                        Some(tx.put_if_version(&next, &versioned.version))
                    }
                    (None, Some(tx)) => Some(tx.put_if_absent(&day_row(workspace_id, add))),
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
            "pricing poll counters kept changing concurrently".into(),
        ))
    }

    async fn meta_days(
        &self,
        workspace_id: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<MetaReportedDay>, RepoError> {
        let rows = self
            .rows(Query::partition(workspace_id).between(format!("{from}#"), format!("{to}#~")))
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| MetaReportedDay {
                date: row.date,
                waba_id: row.waba_id,
                currency: row.currency,
                volume: row.volume,
                cost_micros: row.cost_returned.then_some(row.cost_micros),
                breakdown: row
                    .breakdown
                    .into_iter()
                    .map(|b| MetaBreakdown {
                        market: b.market,
                        category: b.category,
                        volume: b.volume,
                        cost_micros: b.cost_returned.then_some(b.cost_micros),
                    })
                    .collect(),
            })
            .collect())
    }
}
