//! Seam 3: one contract suite for the tables API, run against every impl.
//!
//! Each case is an `async fn(Db)` in `cases`. The `contract!` macro runs every
//! case against the in-memory impl and, with the `dynamodb` feature, against
//! DynamoDB Local (only when `DYNAMODB_ENDPOINT` is set; skipped otherwise).
//! Cases only use the public API: no key layouts, no peeking into storage.

use infra_clock::FakeClock;
use infra_db::{
    Cursor, Db, Entity, Error, Index, Key, MAX_TRANSACTION_ITEMS, Query, Range, Transaction,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A child entity keyed under its parent (items under a parent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Template {
    parent_id: String,
    template_id: String,
    name: String,
    category: String,
    /// Only items with a pending review are in `PENDING` (sparse).
    pending_since: Option<String>,
}

const BY_NAME: Index = Index::new("by_name");
const PENDING: Index = Index::new("pending");

impl Entity for Template {
    const TABLE: &'static str = "template";
    const INDEXES: &'static [Index] = &[BY_NAME, PENDING];

    fn key(&self) -> Key {
        Key::new(&self.parent_id, &self.template_id)
    }

    fn index_key(&self, index: &Index) -> Option<Key> {
        match *index {
            BY_NAME => Some(Key::new(&self.name, &self.parent_id)),
            PENDING => self
                .pending_since
                .as_ref()
                .map(|since| Key::new("all", since)),
            _ => None,
        }
    }
}

fn template(parent: &str, id: &str, name: &str) -> Template {
    Template {
        parent_id: parent.into(),
        template_id: id.into(),
        name: name.into(),
        category: "UTILITY".into(),
        pending_since: None,
    }
}

/// Daily spend counter: atomic adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct DailySpend {
    parent_id: String,
    day: String,
    currency: String,
    micros: i64,
    messages: i64,
}

impl Entity for DailySpend {
    const TABLE: &'static str = "daily_spend";
    fn key(&self) -> Key {
        Key::new(&self.parent_id, &self.day)
    }
}

fn spend(parent: &str, day: &str) -> DailySpend {
    DailySpend {
        parent_id: parent.into(),
        day: day.into(),
        currency: "USD".into(),
        micros: 0,
        messages: 0,
    }
}

/// Dedupe key with TTL retention; one item per partition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct DedupeKey {
    id: String,
    expires_at: i64,
}

impl Entity for DedupeKey {
    const TABLE: &'static str = "dedupe_key";
    fn key(&self) -> Key {
        Key::single(&self.id)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// Counter with TTL (rate-limit window): adds on expiring items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Window {
    id: String,
    slot: String,
    used: i64,
    expires_at: i64,
}

impl Entity for Window {
    const TABLE: &'static str = "window";
    fn key(&self) -> Key {
        Key::new(&self.id, &self.slot)
    }
    fn expires_at(&self) -> Option<i64> {
        Some(self.expires_at)
    }
}

/// An entity that tries to use a name the store keeps for itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Sneaky {
    id: String,
    #[serde(rename = "_ttl")]
    ttl: i64,
}

impl Entity for Sneaky {
    const TABLE: &'static str = "sneaky";
    fn key(&self) -> Key {
        Key::single(&self.id)
    }
}

/// Fake clock start for TTL cases (2001: long past by wall time, so only
/// the injected clock can keep these items alive).
const T: i64 = 1_000_000_000;

fn with_clock(db: Db) -> (Db, FakeClock) {
    let clock = FakeClock::at(T);
    (db.with_clock(Arc::new(clock.clone())), clock)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn ids(items: &[Template]) -> Vec<&str> {
    items.iter().map(|t| t.template_id.as_str()).collect()
}

async fn put_all(db: &Db, items: &[Template]) {
    let templates = db.table::<Template>();
    for t in items {
        templates.put(t).await.unwrap();
    }
}

mod cases {
    use super::*;

    pub async fn get_returns_what_was_put(db: Db) {
        let templates = db.table::<Template>();
        let t = template("parent-1", "tpl-1", "order_update");
        templates.put(&t).await.unwrap();

        assert_eq!(templates.get(&t.key()).await.unwrap(), Some(t));
        assert_eq!(
            templates.get(&Key::new("parent-1", "nope")).await.unwrap(),
            None
        );
    }

    pub async fn put_replaces_item_with_same_key(db: Db) {
        let templates = db.table::<Template>();
        templates
            .put(&template("parent-1", "tpl-1", "old"))
            .await
            .unwrap();
        let new = template("parent-1", "tpl-1", "new");
        templates.put(&new).await.unwrap();

        assert_eq!(templates.get(&new.key()).await.unwrap(), Some(new));
    }

    pub async fn delete_removes_item(db: Db) {
        let templates = db.table::<Template>();
        let t = template("parent-1", "tpl-1", "a");
        templates.put(&t).await.unwrap();
        templates.delete(&t.key()).await.unwrap();
        templates.delete(&t.key()).await.unwrap(); // deleting twice is fine

        assert_eq!(templates.get(&t.key()).await.unwrap(), None);
    }

    pub async fn tables_are_separate(db: Db) {
        // Same partition and sort values in two tables do not collide.
        let t = template("parent-1", "2026-12-01", "a");
        db.table::<Template>().put(&t).await.unwrap();
        db.table::<DailySpend>()
            .put(&spend("parent-1", "2026-12-01"))
            .await
            .unwrap();

        let page = db
            .table::<Template>()
            .query(Query::partition("parent-1"))
            .await
            .unwrap();
        assert_eq!(page.items, vec![t]);
    }

    pub async fn query_returns_partition_in_sort_order(db: Db) {
        put_all(
            &db,
            &[
                template("parent-1", "tpl-c", "c"),
                template("parent-1", "tpl-a", "a"),
                template("parent-2", "tpl-x", "x"),
                template("parent-1", "tpl-b", "b"),
            ],
        )
        .await;
        let templates = db.table::<Template>();

        let page = templates.query(Query::partition("parent-1")).await.unwrap();
        assert_eq!(ids(&page.items), ["tpl-a", "tpl-b", "tpl-c"]);
        assert_eq!(page.next, None);

        let page = templates
            .query(Query::partition("parent-1").reverse())
            .await
            .unwrap();
        assert_eq!(ids(&page.items), ["tpl-c", "tpl-b", "tpl-a"]);

        let page = templates.query(Query::partition("parent-9")).await.unwrap();
        assert!(page.items.is_empty());
    }

    pub async fn query_filters_by_sort_range(db: Db) {
        put_all(
            &db,
            &[
                template("w", "2026-11-30", "a"),
                template("w", "2026-12-01", "b"),
                template("w", "2026-12-15", "c"),
                template("w", "2026-12-31", "d"),
                template("w", "2027-01-01", "e"),
            ],
        )
        .await;
        let templates = db.table::<Template>();
        let q = |r: Range| templates.query(Query::partition("w").range(r));

        let page = q(Range::Prefix("2026-12".into())).await.unwrap();
        assert_eq!(ids(&page.items), ["2026-12-01", "2026-12-15", "2026-12-31"]);

        let page = q(Range::Between("2026-12-01".into(), "2026-12-15".into()))
            .await
            .unwrap();
        assert_eq!(ids(&page.items), ["2026-12-01", "2026-12-15"]);

        let page = q(Range::AtLeast("2026-12-31".into())).await.unwrap();
        assert_eq!(ids(&page.items), ["2026-12-31", "2027-01-01"]);

        let page = q(Range::AtMost("2026-12-01".into())).await.unwrap();
        assert_eq!(ids(&page.items), ["2026-11-30", "2026-12-01"]);
    }

    pub async fn query_pages_with_limit_and_cursor(db: Db) {
        let all: Vec<_> = (0..7)
            .map(|i| template("w", &format!("tpl-{i}"), "n"))
            .collect();
        put_all(&db, &all).await;
        let templates = db.table::<Template>();

        for reverse in [false, true] {
            let mut seen = Vec::new();
            let mut cursor: Option<Cursor> = None;
            loop {
                let mut q = Query::partition("w").limit(3);
                if reverse {
                    q = q.reverse();
                }
                if let Some(c) = cursor.take() {
                    // Cursors survive a round trip through their wire form.
                    q = q.after(Cursor::from_string(c.as_str()));
                }
                let page = templates.query(q).await.unwrap();
                assert!(page.items.len() <= 3);
                seen.extend(page.items.into_iter().map(|t| t.template_id));
                match page.next {
                    Some(c) => cursor = Some(c),
                    None => break,
                }
            }
            let mut expected: Vec<String> = (0..7).map(|i| format!("tpl-{i}")).collect();
            if reverse {
                expected.reverse();
            }
            assert_eq!(seen, expected);
        }

        let first = templates
            .query(Query::partition("w").limit(3))
            .await
            .unwrap();
        assert!(first.next.is_some(), "a partial page has a cursor");
    }

    pub async fn query_declared_index(db: Db) {
        put_all(
            &db,
            &[
                template("parent-2", "tpl-1", "order_update"),
                template("parent-1", "tpl-2", "order_update"),
                template("parent-1", "tpl-3", "promo"),
            ],
        )
        .await;
        let templates = db.table::<Template>();

        let page = templates
            .query(Query::index(BY_NAME, "order_update"))
            .await
            .unwrap();
        assert_eq!(ids(&page.items), ["tpl-2", "tpl-1"]); // by index sort key (parent id)

        let page = templates
            .query(Query::index(BY_NAME, "order_update").prefix("parent-2"))
            .await
            .unwrap();
        assert_eq!(ids(&page.items), ["tpl-1"]);
    }

    pub async fn index_follows_updates_and_is_sparse(db: Db) {
        let templates = db.table::<Template>();
        let mut t = template("w", "tpl-1", "a");
        templates.put(&t).await.unwrap();
        templates.put(&template("w", "tpl-2", "b")).await.unwrap();
        let pending = || templates.query(Query::index(PENDING, "all"));
        assert!(pending().await.unwrap().items.is_empty());

        t.pending_since = Some("2026-12-24".into());
        templates.put(&t).await.unwrap();
        assert_eq!(ids(&pending().await.unwrap().items), ["tpl-1"]);

        // Renamed: old index key is gone.
        t.name = "renamed".into();
        templates.put(&t).await.unwrap();
        let by_old = templates.query(Query::index(BY_NAME, "a")).await.unwrap();
        assert!(by_old.items.is_empty());
        let by_new = templates
            .query(Query::index(BY_NAME, "renamed"))
            .await
            .unwrap();
        assert_eq!(ids(&by_new.items), ["tpl-1"]);

        templates.delete(&t.key()).await.unwrap();
        assert!(pending().await.unwrap().items.is_empty());
    }

    pub async fn query_index_pages_with_cursor(db: Db) {
        let all: Vec<_> = (0..5)
            .map(|i| template(&format!("parent-{i}"), "tpl", "same"))
            .collect();
        put_all(&db, &all).await;
        let templates = db.table::<Template>();

        let mut seen = Vec::new();
        let mut q = Query::index(BY_NAME, "same").limit(2);
        loop {
            let page = templates.query(q.clone()).await.unwrap();
            seen.extend(page.items.into_iter().map(|t| t.parent_id));
            match page.next {
                Some(c) => q = Query::index(BY_NAME, "same").limit(2).after(c),
                None => break,
            }
        }
        assert_eq!(
            seen,
            ["parent-0", "parent-1", "parent-2", "parent-3", "parent-4"]
        );
    }

    pub async fn undeclared_index_is_rejected(db: Db) {
        let result = db
            .table::<DailySpend>()
            .query(Query::index(BY_NAME, "x"))
            .await;
        assert!(matches!(result, Err(Error::Invalid(_))));
    }

    pub async fn put_if_absent_first_writer_wins(db: Db) {
        let templates = db.table::<Template>();
        let first = template("w", "tpl-1", "first");
        templates.put_if_absent(&first).await.unwrap();

        let second = templates
            .put_if_absent(&template("w", "tpl-1", "second"))
            .await;
        assert!(matches!(second, Err(Error::ConditionFailed)));
        assert_eq!(templates.get(&first.key()).await.unwrap(), Some(first));

        // Absent again after delete.
        templates.delete(&Key::new("w", "tpl-1")).await.unwrap();
        templates
            .put_if_absent(&template("w", "tpl-1", "third"))
            .await
            .unwrap();
    }

    pub async fn put_if_version_detects_concurrent_write(db: Db) {
        let templates = db.table::<Template>();
        let key = Key::new("w", "tpl-1");
        let v1 = templates.put(&template("w", "tpl-1", "v1")).await.unwrap();
        let read = templates.get_versioned(&key).await.unwrap().unwrap();
        assert_eq!(read.version, v1);

        // Writer A updates using the version it read.
        let v2 = templates
            .put_if_version(&template("w", "tpl-1", "a"), &read.version)
            .await
            .unwrap();
        assert_ne!(v2, v1);

        // Writer B still holds the old version: rejected, A's write stays.
        let b = templates
            .put_if_version(&template("w", "tpl-1", "b"), &read.version)
            .await;
        assert!(matches!(b, Err(Error::ConditionFailed)));
        assert_eq!(templates.get(&key).await.unwrap().unwrap().name, "a");

        // A version check on a missing item fails too.
        let missing = templates
            .put_if_version(&template("w", "tpl-9", "x"), &v2)
            .await;
        assert!(matches!(missing, Err(Error::ConditionFailed)));
        assert_eq!(templates.get(&Key::new("w", "tpl-9")).await.unwrap(), None);
    }

    pub async fn add_creates_then_increments(db: Db) {
        let counters = db.table::<DailySpend>();
        let seed = spend("w", "2026-12-26");

        let after = counters.add(&seed, "micros", 1500).await.unwrap();
        assert_eq!(after.micros, 1500);
        assert_eq!(after.currency, "USD");

        let after = counters.add(&seed, "micros", -500).await.unwrap();
        assert_eq!(after.micros, 1000);
        let after = counters.add(&seed, "messages", 1).await.unwrap();
        assert_eq!((after.micros, after.messages), (1000, 1));

        assert_eq!(counters.get(&seed.key()).await.unwrap(), Some(after));
    }

    pub async fn add_keeps_other_fields_and_changes_version(db: Db) {
        let counters = db.table::<DailySpend>();
        let mut seed = spend("w", "d");
        seed.currency = "EUR".into();
        let v1 = counters.put(&seed).await.unwrap();

        let mut other_seed = spend("w", "d");
        other_seed.currency = "IGNORED".into();
        let after = counters.add(&other_seed, "micros", 7).await.unwrap();
        assert_eq!((after.currency.as_str(), after.micros), ("EUR", 7));

        let read = counters.get_versioned(&seed.key()).await.unwrap().unwrap();
        assert_ne!(read.version, v1, "add is a write: old versions go stale");
    }

    pub async fn concurrent_adds_are_not_lost(db: Db) {
        let counters = db.table::<DailySpend>();
        let seed = spend("w", "d");
        let tasks: Vec<_> = (0..20)
            .map(|_| {
                let counters = counters.clone();
                let seed = seed.clone();
                tokio::spawn(async move { counters.add(&seed, "micros", 5).await.unwrap() })
            })
            .collect();
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(
            counters.get(&seed.key()).await.unwrap().unwrap().micros,
            100
        );
    }

    pub async fn add_rejects_non_integer_field(db: Db) {
        let counters = db.table::<DailySpend>();
        let result = counters.add(&spend("w", "d"), "currency", 1).await;
        assert!(matches!(result, Err(Error::Invalid(_))));
        let result = counters.add(&spend("w", "d"), "no_such_field", 1).await;
        assert!(matches!(result, Err(Error::Invalid(_))));
    }

    pub async fn expired_items_are_gone(db: Db) {
        let keys = db.table::<DedupeKey>();
        let old = DedupeKey {
            id: "sha-1".into(),
            expires_at: now() - 10,
        };
        keys.put(&old).await.unwrap();
        assert_eq!(keys.get(&old.key()).await.unwrap(), None);
        assert!(
            keys.query(Query::partition("sha-1"))
                .await
                .unwrap()
                .items
                .is_empty()
        );

        // An expired item counts as absent for put-if-absent.
        let fresh = DedupeKey {
            id: "sha-1".into(),
            expires_at: now() + 3600,
        };
        keys.put_if_absent(&fresh).await.unwrap();
        assert_eq!(keys.get(&fresh.key()).await.unwrap(), Some(fresh.clone()));
        assert!(matches!(
            keys.put_if_absent(&fresh).await,
            Err(Error::ConditionFailed)
        ));
    }

    pub async fn expiry_follows_the_injected_clock(db: Db) {
        // 2001: long past by wall time. Only the injected clock counts.
        let clock = FakeClock::at(1_000_000_000);
        let db = db.with_clock(Arc::new(clock.clone()));
        let keys = db.table::<DedupeKey>();
        let key = DedupeKey {
            id: "sha-clock".into(),
            expires_at: 1_000_000_000 + 60,
        };
        keys.put(&key).await.unwrap();
        assert_eq!(keys.get(&key.key()).await.unwrap(), Some(key.clone()));
        assert!(matches!(
            keys.put_if_absent(&key).await,
            Err(Error::ConditionFailed)
        ));

        clock.advance(60);
        assert_eq!(keys.get(&key.key()).await.unwrap(), None);
        let page = keys.query(Query::partition("sha-clock")).await.unwrap();
        assert!(page.items.is_empty());
        let fresh = DedupeKey {
            expires_at: 1_000_000_000 + 3600,
            ..key
        };
        keys.put_if_absent(&fresh).await.unwrap();
    }

    pub async fn transaction_add_on_expired_item_starts_from_seed(db: Db) {
        let (db, clock) = with_clock(db);
        let windows = db.table::<Window>();
        let seed = |expires_at| Window {
            id: "ip-1".into(),
            slot: "w".into(),
            used: 0,
            expires_at,
        };
        db.transact(Transaction::new().add(&seed(T + 60), "used", 3))
            .await
            .unwrap();
        clock.advance(60); // the item is expired, maybe not yet deleted
        db.transact(Transaction::new().add(&seed(T + 120), "used", 1))
            .await
            .unwrap();
        assert_eq!(
            windows.get(&seed(0).key()).await.unwrap(),
            Some(Window {
                used: 1,
                ..seed(T + 120)
            })
        );
        // A live item still adds up.
        db.transact(Transaction::new().add(&seed(T + 120), "used", 2))
            .await
            .unwrap();
        assert_eq!(windows.get(&seed(0).key()).await.unwrap().unwrap().used, 3);
    }

    pub async fn reserved_field_names_are_rejected(db: Db) {
        let sneaky = Sneaky {
            id: "s".into(),
            ttl: 1,
        };
        assert!(matches!(
            db.table::<Sneaky>().put(&sneaky).await,
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.transact(Transaction::new().put(&sneaky)).await,
            Err(Error::Invalid(_))
        ));
        assert_eq!(db.table::<Sneaky>().get(&sneaky.key()).await.unwrap(), None);
    }

    pub async fn pages_are_full_even_with_expired_items(db: Db) {
        let (db, clock) = with_clock(db);
        let windows = db.table::<Window>();
        // Slots a..f; b, c, d expire first.
        for (slot, ttl) in [
            ("a", 600),
            ("b", 60),
            ("c", 60),
            ("d", 60),
            ("e", 600),
            ("f", 600),
        ] {
            windows
                .put(&Window {
                    id: "p".into(),
                    slot: slot.into(),
                    used: 0,
                    expires_at: T + ttl,
                })
                .await
                .unwrap();
        }
        clock.advance(60);
        let slots =
            |p: &infra_db::Page<Window>| p.items.iter().map(|w| w.slot.clone()).collect::<Vec<_>>();
        let first = windows.query(Query::partition("p").limit(2)).await.unwrap();
        assert_eq!(slots(&first), ["a", "e"]);
        let second = windows
            .query(Query::partition("p").limit(2).after(first.next.unwrap()))
            .await
            .unwrap();
        assert_eq!(slots(&second), ["f"]);
    }

    pub async fn cursors_are_logical_and_checked(db: Db) {
        put_all(
            &db,
            &[
                template("parent-1", "tpl-1", "a"),
                template("parent-1", "tpl-2", "b"),
                template("parent-1", "tpl-3", "c"),
            ],
        )
        .await;
        let templates = db.table::<Template>();
        let page = templates
            .query(Query::partition("parent-1").limit(1))
            .await
            .unwrap();
        let cursor = page.next.unwrap();
        // No physical layout (attribute names, table prefixes) in the wire form.
        for leak in ["PK", "SK", "GSI", "template#", "_v"] {
            assert!(!cursor.as_str().contains(leak), "{}", cursor.as_str());
        }
        // A cursor works on index queries too, and only within its query.
        let by_name = templates
            .query(Query::index(BY_NAME, "b").limit(1))
            .await
            .unwrap();
        assert_eq!(ids(&by_name.items), ["tpl-2"]);
        // Garbage is `Invalid` on every impl.
        assert!(matches!(
            templates
                .query(Query::partition("parent-1").after(Cursor::from_string("not json")))
                .await,
            Err(Error::Invalid(_))
        ));
        // A well-formed cursor from elsewhere is not a backend error.
        let foreign = Cursor::from_string(r#"["tpl-2","other-parent","tpl-2"]"#);
        let rest = templates
            .query(Query::partition("parent-1").after(foreign))
            .await
            .unwrap();
        assert_eq!(ids(&rest.items), ["tpl-3"]);
    }

    pub async fn transaction_applies_all_writes(db: Db) {
        let templates = db.table::<Template>();
        let counters = db.table::<DailySpend>();
        let gone = template("w", "tpl-gone", "g");
        templates.put(&gone).await.unwrap();
        let kept = template("w", "tpl-kept", "k");
        let v = templates.put(&kept).await.unwrap();

        let new = template("w", "tpl-new", "n");
        let mut kept2 = kept.clone();
        kept2.category = "MARKETING".into();
        db.transact(
            Transaction::new()
                .put_if_absent(&new)
                .put_if_version(&kept2, &v)
                .delete::<Template>(&gone.key())
                .add(&spend("w", "d"), "micros", 42),
        )
        .await
        .unwrap();

        assert_eq!(templates.get(&new.key()).await.unwrap(), Some(new));
        assert_eq!(templates.get(&kept.key()).await.unwrap(), Some(kept2));
        assert_eq!(templates.get(&gone.key()).await.unwrap(), None);
        let counter = counters.get(&Key::new("w", "d")).await.unwrap().unwrap();
        assert_eq!(counter.micros, 42);
    }

    pub async fn transaction_is_all_or_nothing(db: Db) {
        let templates = db.table::<Template>();
        let counters = db.table::<DailySpend>();
        let existing = template("w", "tpl-1", "existing");
        templates.put(&existing).await.unwrap();

        let result = db
            .transact(
                Transaction::new()
                    .add(&spend("w", "d"), "micros", 42)
                    .put(&template("w", "tpl-2", "new"))
                    .put_if_absent(&template("w", "tpl-1", "dup")),
            )
            .await;

        assert!(matches!(result, Err(Error::ConditionFailed)));
        assert_eq!(
            templates.get(&existing.key()).await.unwrap(),
            Some(existing)
        );
        assert_eq!(templates.get(&Key::new("w", "tpl-2")).await.unwrap(), None);
        assert_eq!(counters.get(&Key::new("w", "d")).await.unwrap(), None);
    }

    pub async fn transaction_limits(db: Db) {
        let full: Transaction = (0..MAX_TRANSACTION_ITEMS).fold(Transaction::new(), |tx, i| {
            tx.put(&template("w", &format!("tpl-{i:03}"), "n"))
        });
        db.transact(full).await.unwrap();
        let page = db
            .table::<Template>()
            .query(Query::partition("w"))
            .await
            .unwrap();
        assert_eq!(page.items.len(), MAX_TRANSACTION_ITEMS);

        let too_big = (0..=MAX_TRANSACTION_ITEMS).fold(Transaction::new(), |tx, i| {
            tx.put(&template("x", &format!("tpl-{i:03}"), "n"))
        });
        assert!(matches!(db.transact(too_big).await, Err(Error::Invalid(_))));

        let same_item_twice = Transaction::new()
            .put(&template("x", "tpl-1", "a"))
            .delete::<Template>(&Key::new("x", "tpl-1"));
        assert!(matches!(
            db.transact(same_item_twice).await,
            Err(Error::Invalid(_))
        ));
        let page = db
            .table::<Template>()
            .query(Query::partition("x"))
            .await
            .unwrap();
        assert!(page.items.is_empty());
    }

    pub async fn meta_ids_stay_strings(db: Db) {
        // Long numeric ids and odd characters round-trip unchanged.
        let t = template("102290129340398", "1234567890123456789012", "a#b|c");
        db.table::<Template>().put(&t).await.unwrap();
        let back = db.table::<Template>().get(&t.key()).await.unwrap();
        assert_eq!(back, Some(t));
    }
}

macro_rules! contract {
    ($($case:ident),* $(,)?) => {
        mod memory {
            $(
                #[tokio::test]
                async fn $case() {
                    super::cases::$case(infra_db::Db::memory()).await;
                }
            )*
        }

        #[cfg(feature = "dynamodb")]
        mod dynamodb {
            $(
                #[tokio::test]
                async fn $case() {
                    match super::dynamodb_local().await {
                        Some(db) => super::cases::$case(db).await,
                        None => eprintln!(
                            "SKIPPED dynamodb::{}: set DYNAMODB_ENDPOINT (e.g. http://localhost:8000, `make db`) to run against DynamoDB Local",
                            stringify!($case)
                        ),
                    }
                }
            )*
        }
    };
}

/// A fresh, empty physical table in DynamoDB Local per test, or `None` when
/// `DYNAMODB_ENDPOINT` is unset.
#[cfg(feature = "dynamodb")]
async fn dynamodb_local() -> Option<Db> {
    let endpoint = std::env::var("DYNAMODB_ENDPOINT").ok()?;
    let table = format!("contract-{}", uuid_like());
    Some(
        infra_db::dynamodb::local(&endpoint, &table)
            .await
            .expect("create table in DynamoDB Local"),
    )
}

#[cfg(feature = "dynamodb")]
fn uuid_like() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        now(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

contract!(
    get_returns_what_was_put,
    put_replaces_item_with_same_key,
    delete_removes_item,
    tables_are_separate,
    query_returns_partition_in_sort_order,
    query_filters_by_sort_range,
    query_pages_with_limit_and_cursor,
    query_declared_index,
    index_follows_updates_and_is_sparse,
    query_index_pages_with_cursor,
    undeclared_index_is_rejected,
    put_if_absent_first_writer_wins,
    put_if_version_detects_concurrent_write,
    add_creates_then_increments,
    add_keeps_other_fields_and_changes_version,
    concurrent_adds_are_not_lost,
    add_rejects_non_integer_field,
    expired_items_are_gone,
    expiry_follows_the_injected_clock,
    transaction_add_on_expired_item_starts_from_seed,
    reserved_field_names_are_rejected,
    pages_are_full_even_with_expired_items,
    cursors_are_logical_and_checked,
    transaction_applies_all_writes,
    transaction_is_all_or_nothing,
    transaction_limits,
    meta_ids_stay_strings,
);
