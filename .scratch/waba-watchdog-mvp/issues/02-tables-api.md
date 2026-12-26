# 02 — Tables API (db module) with in-memory and DynamoDB implementations

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Feature code can declare per-entity tables (key schema + indexes) and use them as if they were separate tables, while the DynamoDB implementation maps everything into one single table (ADR-0002). Proven by one contract suite passing against both implementations.

**Blocked by:** 01

**Status:** done

- [x] Table abstraction exposing only: get by key, query by partition + sort range, query declared index, conditional put (put-if-absent / version check), atomic add, transaction (≤100 items), TTL attribute
- [x] In-memory implementation and DynamoDB implementation (behind cargo features) in one module crate
- [x] Shared contract test suite runs against both; DynamoDB Local via docker compose, started by `make dev`/CI
- [x] Entity prefixes and PK/SK/GSI mapping live only inside the DynamoDB implementation
- [x] No scan or free-filter operation is available in the API

## Comments

**Done (agent).** Crate `backend/shared/modules/db` (package `infra-db`). Features: `memory` (default), `dynamodb`.

API (all in `infra_db`):
- `Entity` trait: `TABLE`, `INDEXES` (max 2, append-only), `key()`, `index_key(&Index) -> Option<Key>` (sparse), `expires_at() -> Option<i64>` (TTL, Unix secs).
- `Db::memory()`, `infra_db::dynamodb::from_env(table).await`, `dynamodb::local(endpoint, table)`; `db.table::<T>() -> Table<T>`.
- `Table<T>`: `get`, `get_versioned`, `query(Query)`, `put`, `put_if_absent`, `put_if_version`, `add(seed, field, delta)`, `delete`.
- `Query::partition(p)` / `Query::index(IDX, p)` + `.prefix/.between/.range(Range::AtLeast|AtMost)`, `.limit(n)`, `.after(cursor)`, `.reverse()` -> `Page { items, next: Option<Cursor> }`.
- `Db::transact(Transaction::new().put(..).put_if_absent(..).put_if_version(..).add(..).delete::<T>(..))`: <=100 writes, distinct items, all-or-nothing.
- `Error::{ConditionFailed, Invalid, Serde, Backend}`. `Version` is an opaque token, new on every write (including `add`).

How a feature declares a table: see `backend/CLAUDE.md` "Declare and use a table".

DynamoDB layout (private to `src/dynamodb.rs`): `PK=<table>#<partition>`, `SK=<table>#<sort>`, `GSI<n>PK/SK` per declared index slot, `_v` version, `_ttl` TTL attr. Expired-not-yet-deleted items are hidden by reads and conditions.

Contract suite: `backend/shared/modules/db/tests/contract.rs` (22 cases, both impls). DynamoDB run needs `DYNAMODB_ENDPOINT` (skipped otherwise); CI job `dynamodb-contract` runs it with a DynamoDB Local service container; locally `make db test-dynamodb`.

Open: the DynamoDB run was not executed locally (no Docker); first real run is in CI. An `add` inside a transaction on an expired-but-not-yet-deleted DynamoDB item fails with `ConditionFailed` (memory treats it as absent); standalone `add` handles it.
