//! In-process impl: one ordered map per logical table. For tests and local dev.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::Value;

use crate::backend::{
    Backend, Condition, RawPage, RawQuery, Row, Stored, Write, decode_cursor, encode_cursor,
};
use crate::{Error, Key, Range};

type Tables = HashMap<&'static str, BTreeMap<Key, Row>>;

#[derive(Default)]
pub(crate) struct Memory {
    tables: Mutex<Tables>,
}

impl Memory {
    fn lock(&self) -> std::sync::MutexGuard<'_, Tables> {
        self.tables.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn live(row: &Row, now: i64) -> bool {
    row.expires_at.is_none_or(|t| t > now)
}

fn stored(row: &Row) -> Stored {
    Stored {
        item: row.item.clone(),
        version: row.version.clone(),
    }
}

fn in_range(sort: &str, range: &Range) -> bool {
    match range {
        Range::All => true,
        Range::Prefix(p) => sort.starts_with(p.as_str()),
        Range::Between(a, b) => a.as_str() <= sort && sort <= b.as_str(),
        Range::AtLeast(a) => a.as_str() <= sort,
        Range::AtMost(b) => sort <= b.as_str(),
    }
}

/// Checks the condition and returns the new row, without storing it.
fn apply(tables: &Tables, write: &Write, now: i64) -> Result<Option<Row>, Error> {
    let (table, key) = write.target();
    let current = tables
        .get(table)
        .and_then(|t| t.get(key))
        .filter(|r| live(r, now));
    match write {
        Write::Put { row, condition } => {
            let ok = match condition {
                Condition::Always => true,
                Condition::IfAbsent => current.is_none(),
                Condition::IfVersion(v) => current.is_some_and(|c| &c.version == v),
            };
            if !ok {
                return Err(Error::ConditionFailed);
            }
            Ok(Some(row.clone()))
        }
        Write::Add { seed, attr, delta } => {
            let Some(current) = current else {
                return Ok(Some(seed.clone()));
            };
            let old = match current.item.get(attr) {
                None => 0,
                Some(v) => v.as_i64().ok_or_else(|| {
                    Error::Invalid(format!("{table}: {attr:?} is not an integer"))
                })?,
            };
            let new = old
                .checked_add(*delta)
                .ok_or_else(|| Error::Invalid(format!("{table}: {attr:?} overflows")))?;
            let mut row = current.clone();
            row.item.insert(attr.clone(), Value::from(new));
            row.version = seed.version.clone();
            Ok(Some(row))
        }
        Write::Delete { .. } => Ok(None),
    }
}

fn store(tables: &mut Tables, write: &Write, new: Option<Row>) {
    let (table, key) = write.target();
    let t = tables.entry(table).or_default();
    match new {
        Some(row) => {
            t.insert(key.clone(), row);
        }
        None => {
            t.remove(key);
        }
    }
}

#[async_trait]
impl Backend for Memory {
    async fn get(&self, table: &'static str, key: &Key, now: i64) -> Result<Option<Stored>, Error> {
        Ok(self
            .lock()
            .get(table)
            .and_then(|t| t.get(key))
            .filter(|r| live(r, now))
            .map(stored))
    }

    async fn query(&self, q: RawQuery, now: i64) -> Result<RawPage, Error> {
        let tables = self.lock();
        let Some(rows) = tables.get(q.table) else {
            return Ok(RawPage {
                items: vec![],
                next: None,
            });
        };
        // Order key: (sort key in the queried key space, primary key) so the
        // order is total and the cursor is the last order key returned.
        let mut hits: Vec<((String, Key), &Row)> = rows
            .values()
            .filter(|r| live(r, now))
            .filter_map(|r| {
                let k = match q.index {
                    None => &r.key,
                    Some(slot) => r.indexes.get(slot)?.as_ref()?,
                };
                (k.partition == q.partition && in_range(&k.sort, &q.range))
                    .then(|| ((k.sort.clone(), r.key.clone()), r))
            })
            .collect();
        hits.sort_by(|a, b| a.0.cmp(&b.0));
        if q.reverse {
            hits.reverse();
        }
        if let Some(after) = &q.after {
            let (sort, mut key) = decode_cursor(after)?;
            if q.index.is_none() {
                // Primary query: the position is always inside the queried
                // partition (as the DynamoDB impl rebuilds it).
                key = crate::Key::new(&q.partition, &sort);
            }
            let after = (sort, key);
            hits.retain(|(k, _)| if q.reverse { *k < after } else { *k > after });
        }
        let limit = q.limit.unwrap_or(usize::MAX);
        let more = hits.len() > limit;
        hits.truncate(limit);
        let next = match hits.last() {
            Some(((s, k), _)) if more => Some(encode_cursor(s, k)?),
            _ => None,
        };
        Ok(RawPage {
            items: hits.into_iter().map(|(_, r)| stored(r)).collect(),
            next,
        })
    }

    async fn write(&self, write: Write, now: i64) -> Result<Option<Stored>, Error> {
        let mut tables = self.lock();
        let new = apply(&tables, &write, now)?;
        let out = new.as_ref().map(stored);
        store(&mut tables, &write, new);
        Ok(out)
    }

    async fn transact(&self, writes: Vec<Write>, now: i64) -> Result<(), Error> {
        let mut tables = self.lock();
        let new = writes
            .iter()
            .map(|w| apply(&tables, w, now))
            .collect::<Result<Vec<_>, _>>()?;
        for (w, n) in writes.iter().zip(new) {
            store(&mut tables, w, n);
        }
        Ok(())
    }
}
