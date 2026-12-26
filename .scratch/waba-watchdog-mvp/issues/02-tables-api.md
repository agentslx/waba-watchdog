# 02 — Tables API (db module) with in-memory and DynamoDB implementations

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Feature code can declare per-entity tables (key schema + indexes) and use them as if they were separate tables, while the DynamoDB implementation maps everything into one single table (ADR-0002). Proven by one contract suite passing against both implementations.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] Table abstraction exposing only: get by key, query by partition + sort range, query declared index, conditional put (put-if-absent / version check), atomic add, transaction (≤100 items), TTL attribute
- [ ] In-memory implementation and DynamoDB implementation (behind cargo features) in one module crate
- [ ] Shared contract test suite runs against both; DynamoDB Local via docker compose, started by `make dev`/CI
- [ ] Entity prefixes and PK/SK/GSI mapping live only inside the DynamoDB implementation
- [ ] No scan or free-filter operation is available in the API
