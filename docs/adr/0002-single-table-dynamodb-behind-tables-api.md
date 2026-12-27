# Single-table DynamoDB behind a per-entity tables API

We store everything in one DynamoDB table (always-free 25GB, never pauses, conditional writes give idempotency, atomic counters give usage totals). Code above the datasource sees per-entity "tables" (users, workspaces...) with declared keys and indexes; only the DynamoDB implementation maps them to `PK`/`SK`/`GSI*` with entity prefixes, so a later move to Postgres stays cheap. The tables API allows only what DynamoDB does cheaply — get by key, query partition + sort range, declared indexes, conditional put, atomic add, small transactions — so no hidden scans.

## Considered Options

- Neon Postgres: free compute hours run out when webhooks/cron keep it awake 24/7.
- Supabase: free projects pause after 7 idle days — fatal for a product that must always answer webhooks and schedules.
- Raw single-table access in domain code: rejected, harder to read and to migrate.

## Addendum (2026-12-27): per-entity IAM

With one table, IAM cannot scope a Lambda by table ARN. The deployment grants each Lambda DynamoDB actions only on items whose partition key starts with one of its entities: `dynamodb:LeadingKeys` = `<entity>#*` (`deployment/src/backend.ts`, `leadingKeys`; entity list per domain in `deployment/src/domains.ts`, checked against the crates by `make deploy-test`). This is the one place outside the DynamoDB impl that knows a piece of the key layout: every `PK` and `GSI<n>PK` starts with `<entity>#`. Feature code and tests still never see it. A layout change in `backend/shared/modules/db/src/dynamodb.rs` must keep that prefix or change the grant in the same commit.
