//! Per-entity tables API (ADR-0002).
//!
//! Feature code declares an [`Entity`] (table name, key, optional indexes and
//! TTL) and uses `db.table::<T>()` as if each entity had its own table. Only
//! cheap operations exist: get by key, query one partition by sort range or
//! prefix, query a declared index, conditional put, atomic add, delete and
//! small transactions. There is no scan and no free filter, on purpose.
//!
//! Impls (cargo features): `memory` (default; tests and local dev) and
//! `dynamodb` (one physical table; key layout is private to that impl).
//!
//! ```
//! use infra_db::{Db, Entity, Index, Key, Query};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Template { parent_id: String, template_id: String, name: String }
//!
//! const BY_NAME: Index = Index::new("by_name");
//!
//! impl Entity for Template {
//!     const TABLE: &'static str = "template";
//!     const INDEXES: &'static [Index] = &[BY_NAME];
//!     fn key(&self) -> Key { Key::new(&self.parent_id, &self.template_id) }
//!     fn index_key(&self, index: &Index) -> Option<Key> {
//!         (*index == BY_NAME).then(|| Key::new(&self.name, &self.parent_id))
//!     }
//! }
//!
//! # async fn demo() -> Result<(), infra_db::Error> {
//! let templates = Db::memory().table::<Template>();
//! let page = templates.query(Query::partition("parent-1").prefix("tpl-")).await?;
//! # Ok(()) }
//! ```

mod backend;
#[cfg(feature = "dynamodb")]
pub mod dynamodb;
#[cfg(feature = "memory")]
mod memory;
#[cfg(all(feature = "memory", feature = "dynamodb"))]
mod select;

#[cfg(all(feature = "memory", feature = "dynamodb"))]
pub use select::{DEFAULT_TABLE, DbConfig};

use std::marker::PhantomData;
use std::sync::Arc;

use infra_clock::{SharedClock, SystemClock};
use serde::Serialize;
use serde::de::DeserializeOwned;

use backend::{Backend, Row, Stored, Write};

/// Runs each `async fn case(db: Db)` of a module's contract suite against
/// the in-memory store and DynamoDB Local (a fresh table per case; skipped
/// unless `DYNAMODB_ENDPOINT` is set, e.g. `make test-dynamodb`). For modules
/// that own a table (flags, health, audit). Needs dev-dependencies
/// `infra-db` with feature `dynamodb` and `tokio`.
///
/// ```ignore
/// async fn lists_newest_first(db: Db) { .. }
/// infra_db::contract_suite!(lists_newest_first, ...);
/// ```
#[cfg(feature = "dynamodb")]
#[macro_export]
macro_rules! contract_suite {
    ($($case:ident),* $(,)?) => {
        mod memory {
            $(
                #[tokio::test]
                async fn $case() {
                    super::$case($crate::Db::memory()).await;
                }
            )*
        }

        mod dynamodb {
            $(
                #[tokio::test]
                async fn $case() {
                    match $crate::dynamodb::fresh_local_table().await {
                        Some(db) => super::$case(db).await,
                        None => eprintln!(
                            "SKIPPED dynamodb::{}: set DYNAMODB_ENDPOINT to run against DynamoDB Local",
                            stringify!($case)
                        ),
                    }
                }
            )*
        }
    };
}

/// Most writes one [`Transaction`] may hold (DynamoDB's limit).
pub const MAX_TRANSACTION_ITEMS: usize = 100;
/// Most indexes one entity may declare.
pub const MAX_INDEXES: usize = 2;

/// Primary or index key: a partition plus a sort key inside it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub partition: String,
    pub sort: String,
}

impl Key {
    pub fn new(partition: impl Into<String>, sort: impl Into<String>) -> Self {
        Key {
            partition: partition.into(),
            sort: sort.into(),
        }
    }

    /// Key for an entity with one item per partition (no sort key).
    pub fn single(partition: impl Into<String>) -> Self {
        Key::new(partition, "")
    }
}

/// A declared secondary index. Declare it as a `const` and list it in
/// [`Entity::INDEXES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Index {
    pub name: &'static str,
}

impl Index {
    pub const fn new(name: &'static str) -> Self {
        Index { name }
    }
}

/// An item type stored in its own (logical) table.
pub trait Entity: Serialize + DeserializeOwned + Send + Sync + 'static {
    /// Logical table name: lowercase, unique, no `#`.
    const TABLE: &'static str;
    /// Declared indexes (at most [`MAX_INDEXES`]).
    const INDEXES: &'static [Index] = &[];

    /// Primary key, derived from the item's fields.
    fn key(&self) -> Key;

    /// Key of this item in `index`; `None` keeps the item out of it (sparse).
    fn index_key(&self, _index: &Index) -> Option<Key> {
        None
    }

    /// Unix seconds after which the item is gone (TTL retention).
    fn expires_at(&self) -> Option<i64> {
        None
    }
}

/// Opaque token that changes on every write of an item. Use it for
/// optimistic concurrency with [`Table::put_if_version`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version(pub(crate) String);

impl Version {
    fn fresh() -> Self {
        Version(uuid::Uuid::new_v4().simple().to_string())
    }
}

/// An item with its current [`Version`].
#[derive(Debug, Clone, PartialEq)]
pub struct Versioned<T> {
    pub item: T,
    pub version: Version,
}

/// Opaque position to continue a query from ([`Query::after`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cursor(pub(crate) String);

impl Cursor {
    /// Wire form, e.g. to hand to an API client.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Rebuilds a cursor from [`Cursor::as_str`].
    pub fn from_string(s: impl Into<String>) -> Self {
        Cursor(s.into())
    }
}

/// Which sort keys of the partition a query returns (bounds inclusive).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Range {
    All,
    Prefix(String),
    Between(String, String),
    AtLeast(String),
    AtMost(String),
}

/// One partition of a table or of a declared index, in sort-key order.
#[derive(Debug, Clone)]
pub struct Query {
    index: Option<Index>,
    partition: String,
    range: Range,
    limit: Option<usize>,
    after: Option<Cursor>,
    reverse: bool,
}

impl Query {
    /// All items whose primary partition is `partition`.
    pub fn partition(partition: impl Into<String>) -> Self {
        Query {
            index: None,
            partition: partition.into(),
            range: Range::All,
            limit: None,
            after: None,
            reverse: false,
        }
    }

    /// All items whose key in the declared `index` has this partition.
    pub fn index(index: Index, partition: impl Into<String>) -> Self {
        Query {
            index: Some(index),
            ..Query::partition(partition)
        }
    }

    pub fn range(mut self, range: Range) -> Self {
        self.range = range;
        self
    }

    pub fn prefix(self, prefix: impl Into<String>) -> Self {
        self.range(Range::Prefix(prefix.into()))
    }

    pub fn between(self, from: impl Into<String>, to: impl Into<String>) -> Self {
        self.range(Range::Between(from.into(), to.into()))
    }

    /// At most `limit` items per page.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Continue after the page that returned `cursor`.
    pub fn after(mut self, cursor: Cursor) -> Self {
        self.after = Some(cursor);
        self
    }

    /// Descending sort-key order.
    pub fn reverse(mut self) -> Self {
        self.reverse = true;
        self
    }
}

/// One page of query results. `next` is set when more items may follow.
#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<Cursor>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A put/transaction condition did not hold (item exists, version moved).
    #[error("condition failed")]
    ConditionFailed,
    /// The request breaks an API rule (undeclared index, >100 writes, ...).
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("item (de)serialization failed: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("storage error: {0}")]
    Backend(String),
}

/// Handle to the store. Cheap to clone; build once in the composition root.
///
/// A clock decides when items with [`Entity::expires_at`] are gone (wall
/// clock by default). Tests with a fake clock pass the same clock through
/// [`Db::with_clock`], so TTL follows the test's time, not the wall clock.
#[derive(Clone)]
pub struct Db {
    backend: Arc<dyn Backend>,
    clock: SharedClock,
}

impl Db {
    /// Fresh, empty in-process store.
    #[cfg(feature = "memory")]
    pub fn memory() -> Self {
        Db::new(Arc::new(memory::Memory::default()))
    }

    #[cfg_attr(not(any(feature = "memory", feature = "dynamodb")), allow(dead_code))]
    fn new(backend: Arc<dyn Backend>) -> Self {
        Db {
            backend,
            clock: Arc::new(SystemClock),
        }
    }

    /// Same store, with expiry (TTL) judged by `clock`. Give it the clock
    /// the rest of the app uses (`Infra.clock`).
    pub fn with_clock(mut self, clock: SharedClock) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> i64 {
        self.clock.now()
    }

    /// The logical table of `T`.
    ///
    /// # Panics
    /// When `T`'s declaration is invalid (bad table name, too many or
    /// duplicate indexes). That is a programming error, caught at startup.
    pub fn table<T: Entity>(&self) -> Table<T> {
        validate::<T>();
        Table {
            db: self.clone(),
            _entity: PhantomData,
        }
    }

    /// Runs all writes of `tx` atomically: all apply or none do.
    pub async fn transact(&self, tx: Transaction) -> Result<(), Error> {
        let writes = tx.writes?;
        if writes.is_empty() {
            return Ok(());
        }
        if writes.len() > MAX_TRANSACTION_ITEMS {
            return Err(Error::Invalid(format!(
                "transaction has {} writes, max is {MAX_TRANSACTION_ITEMS}",
                writes.len()
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for w in &writes {
            if !seen.insert(w.target()) {
                return Err(Error::Invalid(
                    "transaction writes the same item twice".into(),
                ));
            }
        }
        self.backend.transact(writes, self.now()).await
    }
}

fn validate<T: Entity>() {
    let t = T::TABLE;
    assert!(
        !t.is_empty()
            && t.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        "entity table name {t:?} must be non-empty [a-z0-9_]"
    );
    assert!(
        T::INDEXES.len() <= MAX_INDEXES,
        "{t}: at most {MAX_INDEXES} indexes"
    );
    for (i, a) in T::INDEXES.iter().enumerate() {
        assert!(
            T::INDEXES[..i].iter().all(|b| b.name != a.name),
            "{t}: duplicate index {:?}",
            a.name
        );
    }
}

/// Typed access to one entity's logical table.
pub struct Table<T> {
    db: Db,
    _entity: PhantomData<fn() -> T>,
}

impl<T> Clone for Table<T> {
    fn clone(&self) -> Self {
        Table {
            db: self.db.clone(),
            _entity: PhantomData,
        }
    }
}

impl<T: Entity> Table<T> {
    pub async fn get(&self, key: &Key) -> Result<Option<T>, Error> {
        Ok(self.get_versioned(key).await?.map(|v| v.item))
    }

    pub async fn get_versioned(&self, key: &Key) -> Result<Option<Versioned<T>>, Error> {
        self.db
            .backend
            .get(T::TABLE, key, self.db.now())
            .await?
            .map(decode)
            .transpose()
    }

    pub async fn query(&self, query: Query) -> Result<Page<T>, Error> {
        let index = query.index.map(slot::<T>).transpose()?;
        let page = self
            .db
            .backend
            .query(
                backend::RawQuery {
                    table: T::TABLE,
                    index,
                    partition: query.partition,
                    range: query.range,
                    limit: query.limit,
                    after: query.after,
                    reverse: query.reverse,
                },
                self.db.now(),
            )
            .await?;
        Ok(Page {
            items: page
                .items
                .into_iter()
                .map(|s| decode(s).map(|v| v.item))
                .collect::<Result<_, _>>()?,
            next: page.next,
        })
    }

    /// Writes `item`, replacing any item with the same key.
    pub async fn put(&self, item: &T) -> Result<Version, Error> {
        self.put_when(item, backend::Condition::Always).await
    }

    /// Writes `item` only if no item has its key. First writer wins; later
    /// ones get [`Error::ConditionFailed`].
    pub async fn put_if_absent(&self, item: &T) -> Result<Version, Error> {
        self.put_when(item, backend::Condition::IfAbsent).await
    }

    /// Writes `item` only if the stored item still has `version`.
    pub async fn put_if_version(&self, item: &T, version: &Version) -> Result<Version, Error> {
        self.put_when(item, backend::Condition::IfVersion(version.clone()))
            .await
    }

    /// Atomically adds `delta` to the integer field `field` and returns the
    /// item after the add. When no item exists, `seed` is stored with
    /// `field = delta`. Other fields of an existing item are kept.
    pub async fn add(&self, seed: &T, field: &str, delta: i64) -> Result<T, Error> {
        let write = add_write(seed, field, delta)?;
        let stored = self.db.backend.write(write, self.db.now()).await?;
        let stored = stored.ok_or_else(|| Error::Backend("add returned no item".into()))?;
        Ok(decode::<T>(stored)?.item)
    }

    pub async fn delete(&self, key: &Key) -> Result<(), Error> {
        self.db
            .backend
            .write(
                Write::Delete {
                    table: T::TABLE,
                    key: key.clone(),
                },
                self.db.now(),
            )
            .await
            .map(|_| ())
    }

    async fn put_when(&self, item: &T, condition: backend::Condition) -> Result<Version, Error> {
        let row = row(item)?;
        let version = row.version.clone();
        self.db
            .backend
            .write(Write::Put { row, condition }, self.db.now())
            .await?;
        Ok(version)
    }
}

/// Writes across any tables, applied all-or-nothing by [`Db::transact`].
/// At most [`MAX_TRANSACTION_ITEMS`] writes, each on a different item.
pub struct Transaction {
    writes: Result<Vec<Write>, Error>,
}

impl Default for Transaction {
    fn default() -> Self {
        Self::new()
    }
}

impl Transaction {
    pub fn new() -> Self {
        Transaction {
            writes: Ok(Vec::new()),
        }
    }

    pub fn put<T: Entity>(self, item: &T) -> Self {
        self.put_when(item, backend::Condition::Always)
    }

    pub fn put_if_absent<T: Entity>(self, item: &T) -> Self {
        self.put_when(item, backend::Condition::IfAbsent)
    }

    pub fn put_if_version<T: Entity>(self, item: &T, version: &Version) -> Self {
        self.put_when(item, backend::Condition::IfVersion(version.clone()))
    }

    /// Same as [`Table::add`], inside the transaction.
    pub fn add<T: Entity>(self, seed: &T, field: &str, delta: i64) -> Self {
        self.push(add_write(seed, field, delta))
    }

    pub fn delete<T: Entity>(self, key: &Key) -> Self {
        self.push(Ok(Write::Delete {
            table: T::TABLE,
            key: key.clone(),
        }))
    }

    fn put_when<T: Entity>(self, item: &T, condition: backend::Condition) -> Self {
        self.push(row(item).map(|row| Write::Put { row, condition }))
    }

    fn push(mut self, write: Result<Write, Error>) -> Self {
        self.writes = match (self.writes, write) {
            (Ok(mut ws), Ok(w)) => {
                ws.push(w);
                Ok(ws)
            }
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        self
    }
}

fn slot<T: Entity>(index: Index) -> Result<usize, Error> {
    T::INDEXES
        .iter()
        .position(|i| *i == index)
        .ok_or_else(|| Error::Invalid(format!("{}: undeclared index {:?}", T::TABLE, index.name)))
}

fn row<T: Entity>(item: &T) -> Result<Row, Error> {
    validate::<T>();
    let serde_json::Value::Object(map) = serde_json::to_value(item)? else {
        return Err(Error::Invalid(format!(
            "{}: an entity must serialize to an object",
            T::TABLE
        )));
    };
    if let Some(k) = map.keys().find(|k| backend::is_reserved_field(k)) {
        return Err(Error::Invalid(format!(
            "{}: field name {k:?} is reserved by the store",
            T::TABLE
        )));
    }
    Ok(Row {
        table: T::TABLE,
        key: item.key(),
        item: map,
        indexes: T::INDEXES.iter().map(|i| item.index_key(i)).collect(),
        expires_at: item.expires_at(),
        version: Version::fresh(),
    })
}

fn add_write<T: Entity>(seed: &T, field: &str, delta: i64) -> Result<Write, Error> {
    let mut seed = row(seed)?;
    match seed.item.get(field) {
        Some(v) if v.is_i64() || v.is_u64() => {}
        _ => {
            return Err(Error::Invalid(format!(
                "{}: add needs an integer field, {field:?} is not one",
                T::TABLE
            )));
        }
    }
    seed.item.insert(field.to_string(), delta.into());
    Ok(Write::Add {
        seed,
        attr: field.to_string(),
        delta,
    })
}

fn decode<T: Entity>(stored: Stored) -> Result<Versioned<T>, Error> {
    Ok(Versioned {
        item: serde_json::from_value(serde_json::Value::Object(stored.item))?,
        version: stored.version,
    })
}
