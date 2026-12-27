//! The seam between the typed tables API and a storage impl.
//!
//! Everything here is untyped (JSON objects) and crate-private: impls never
//! see entity types, feature code never sees this trait.

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::{Cursor, Error, Key, Range, Version};

pub(crate) type Item = Map<String, Value>;

/// One item ready to be written, with everything derived from its entity.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub table: &'static str,
    pub key: Key,
    pub item: Item,
    /// Index keys by slot (position in `Entity::INDEXES`); `None` = not in that index.
    pub indexes: Vec<Option<Key>>,
    /// Unix seconds; the item is gone (to every read and condition) from then on.
    pub expires_at: Option<i64>,
    /// Version token the write stores.
    pub version: Version,
}

/// An item read back.
#[derive(Debug, Clone)]
pub(crate) struct Stored {
    pub item: Item,
    pub version: Version,
}

#[derive(Debug, Clone)]
pub(crate) enum Condition {
    Always,
    IfAbsent,
    IfVersion(Version),
}

#[derive(Debug, Clone)]
pub(crate) enum Write {
    Put {
        row: Row,
        condition: Condition,
    },
    /// Adds `delta` to the numeric `attr`; creates the item from `seed` (with
    /// `attr = delta`) when absent. Other attributes of an existing item stay.
    Add {
        seed: Row,
        attr: String,
        delta: i64,
    },
    Delete {
        table: &'static str,
        key: Key,
    },
}

impl Write {
    pub fn target(&self) -> (&'static str, &Key) {
        match self {
            Write::Put { row, .. } | Write::Add { seed: row, .. } => (row.table, &row.key),
            Write::Delete { table, key } => (table, key),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RawQuery {
    pub table: &'static str,
    /// `None` = primary key; `Some(slot)` = declared index at that slot.
    pub index: Option<usize>,
    pub partition: String,
    pub range: Range,
    pub limit: Option<usize>,
    pub after: Option<Cursor>,
    pub reverse: bool,
}

#[derive(Debug)]
pub(crate) struct RawPage {
    pub items: Vec<Stored>,
    pub next: Option<Cursor>,
}

/// Entity field names no impl accepts (the DynamoDB impl keeps them for its
/// layout). Checked once in `row()`, so every impl rejects the same names.
const RESERVED_FIELDS: &[&str] = &[
    "PK", "SK", "_v", "_ttl", "GSI1PK", "GSI1SK", "GSI2PK", "GSI2SK",
];

pub(crate) fn is_reserved_field(name: &str) -> bool {
    RESERVED_FIELDS.contains(&name)
}

/// Wire form of a query position, the same for every impl: the sort key in
/// the queried key space (primary or index) plus the item's primary key.
/// Impls rebuild their own start key from it; no layout leaks out.
pub(crate) fn encode_cursor(sort: &str, key: &Key) -> Result<Cursor, Error> {
    Ok(Cursor(serde_json::to_string(&(
        sort,
        &key.partition,
        &key.sort,
    ))?))
}

pub(crate) fn decode_cursor(cursor: &Cursor) -> Result<(String, Key), Error> {
    serde_json::from_str::<(String, String, String)>(&cursor.0)
        .map(|(s, p, ps)| (s, Key::new(p, ps)))
        .map_err(|_| Error::Invalid("bad cursor".into()))
}

/// `now` (Unix seconds, from the `Db`'s injected clock) decides which items
/// are expired, for every read and condition.
#[async_trait]
pub(crate) trait Backend: Send + Sync {
    async fn get(&self, table: &'static str, key: &Key, now: i64) -> Result<Option<Stored>, Error>;
    async fn query(&self, query: RawQuery, now: i64) -> Result<RawPage, Error>;
    /// Returns the stored item after the write (`None` for a delete).
    async fn write(&self, write: Write, now: i64) -> Result<Option<Stored>, Error>;
    /// All-or-nothing. Callers guarantee 1..=100 writes on distinct items.
    async fn transact(&self, writes: Vec<Write>, now: i64) -> Result<(), Error>;
}
