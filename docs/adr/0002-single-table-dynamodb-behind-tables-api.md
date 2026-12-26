# Single-table DynamoDB behind a per-entity tables API

We store everything in one DynamoDB table (always-free 25GB, never pauses, conditional writes give idempotency, atomic counters give spend totals). Code above the datasource sees per-entity "tables" (users, alerts...) with declared keys and indexes; only the DynamoDB implementation maps them to `PK`/`SK`/`GSI*` with entity prefixes, so a later move to Postgres stays cheap. The tables API allows only what DynamoDB does cheaply — get by key, query partition + sort range, declared indexes, conditional put, atomic add, small transactions — so no hidden scans.

## Considered Options

- Neon Postgres: free compute hours run out when webhooks/cron keep it awake 24/7.
- Supabase: free projects pause after 7 idle days — fatal for a watchdog.
- Raw single-table access in domain code: rejected, harder to read and to migrate.
