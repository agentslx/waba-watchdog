//! System health counters: tiny atomic counters per UTC day that any
//! domain bumps on failures (failed deliveries, dead letters, job and poll
//! errors). The admin portal lists them (`GET /admin/health`).
//!
//! Storage: table `health_counter` over the tables API (ADR-0002), key
//! `<YYYY-MM-DD>` / `<counter>`, one atomic add per increment, rows expire
//! after [`RETENTION_DAYS`]. Reading N days = N partition queries.
//! In-memory in tests and local dev through `Db::memory()`.
//!
//! ```ignore
//! let health = HealthCounters::new(db.clone(), clock.clone()); // once, composition root
//! health.incr(counters::JOB_ERROR, 1).await;                   // best effort, never fails the caller
//! health.incr("ingest.dead_letter", 1).await;                  // or a domain-scoped name
//! ```
//!
//! Only the composition root, `data/` and `presentation/` hold it; domain
//! code reports through its own port.

use std::collections::BTreeMap;

use infra_clock::{DAY, SharedClock};
use infra_db::{Db, Entity, Key, Query};
use serde::{Deserialize, Serialize};

/// Well-known counter names. Domains may also use `<domain>.<what>`
/// (`[a-z0-9_.]`, at most 64 chars).
pub mod counters {
    /// A notification that could not be delivered (permanent error).
    pub const DELIVERY_FAILED: &str = "delivery_failed";
    /// An event or job that ended in a dead-letter queue.
    pub const DEAD_LETTER: &str = "dead_letter";
    /// A scheduled job that failed.
    pub const JOB_ERROR: &str = "job_error";
    /// A Meta polling call that failed.
    pub const POLL_ERROR: &str = "poll_error";
    /// An event handler that failed (SNS retries it).
    pub const EVENT_ERROR: &str = "event_error";

    pub const ALL: [&str; 5] = [
        DELIVERY_FAILED,
        DEAD_LETTER,
        JOB_ERROR,
        POLL_ERROR,
        EVENT_ERROR,
    ];
}

/// Most days one read returns.
pub const MAX_DAYS: usize = 31;
/// Counter rows are kept this long.
pub const RETENTION_DAYS: i64 = 90;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid counter name {0:?}")]
    InvalidName(String),
    #[error("storage error: {0}")]
    Storage(#[from] infra_db::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterRow {
    pub day: String,
    pub counter: String,
    pub count: i64,
    pub expires_at: i64,
}

impl Entity for CounterRow {
    const TABLE: &'static str = "health_counter";
    fn key(&self) -> Key {
        Key::new(&self.day, &self.counter)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// Counters of one UTC day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCounters {
    /// `YYYY-MM-DD` (UTC).
    pub day: String,
    pub counts: BTreeMap<String, i64>,
}

impl DayCounters {
    pub fn count(&self, counter: &str) -> i64 {
        self.counts.get(counter).copied().unwrap_or(0)
    }
}

#[derive(Clone)]
pub struct HealthCounters {
    db: Db,
    clock: SharedClock,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

impl HealthCounters {
    /// `clock` also decides when rows expire (see [`Db::with_clock`]).
    pub fn new(db: Db, clock: SharedClock) -> Self {
        Self {
            db: db.with_clock(clock.clone()),
            clock,
        }
    }

    /// Adds `by` to today's `counter`. Best effort: an error is logged,
    /// never returned (health reporting must not fail the caller).
    pub async fn incr(&self, counter: &str, by: i64) {
        if let Err(e) = self.try_incr(counter, by).await {
            tracing::warn!(counter, error = %e, "health counter not updated");
        }
    }

    pub async fn try_incr(&self, counter: &str, by: i64) -> Result<(), Error> {
        if !valid_name(counter) {
            return Err(Error::InvalidName(counter.to_owned()));
        }
        let now = self.clock.now();
        let seed = CounterRow {
            day: day_of(now),
            counter: counter.to_owned(),
            count: 0,
            expires_at: now + RETENTION_DAYS * DAY,
        };
        self.db
            .table::<CounterRow>()
            .add(&seed, "count", by)
            .await?;
        Ok(())
    }

    /// The last `n` UTC days (capped at [`MAX_DAYS`]), today first. Days
    /// without counts are included with empty counts.
    pub async fn days(&self, n: usize) -> Result<Vec<DayCounters>, Error> {
        let now = self.clock.now();
        let table = self.db.table::<CounterRow>();
        let mut out = Vec::new();
        for i in 0..n.clamp(1, MAX_DAYS) {
            let day = day_of(now - i as i64 * DAY);
            let mut counts = BTreeMap::new();
            let mut cursor = None;
            loop {
                let mut q = Query::partition(day.clone()).limit(100);
                if let Some(c) = cursor.take() {
                    q = q.after(c);
                }
                let page = table.query(q).await?;
                counts.extend(page.items.into_iter().map(|r| (r.counter, r.count)));
                match page.next {
                    Some(c) => cursor = Some(c),
                    None => break,
                }
            }
            out.push(DayCounters { day, counts });
        }
        Ok(out)
    }
}

/// `YYYY-MM-DD` (UTC) of a Unix time (H. Hinnant's civil-from-days).
pub fn day_of(unix: i64) -> String {
    let z = unix.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
