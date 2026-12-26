# 12 — Admin: Plan overrides, feature flags, system health

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator can override a Workspace's Plan or Entitlements, toggle feature flags globally or per Workspace, and see a system health view (free-tier usage, dead-letter counts, failed deliveries, job errors).

**Blocked by:** 09, 08

**Status:** done

- [x] Override Plan/Entitlements with reason and audit entry
- [x] Feature flags readable by all domains; admin UI to toggle
- [x] System health view with counters from domains and AWS usage where available
- [x] Seam-1 tests for overrides and flags

## Comments

**Done (agent).** Built:
- New modules: `infra-flags` (flag store + cached reader), `infra-health` (atomic counters per UTC day), `infra-audit` (shared audit log). Each owns its table; contract suites in `shared/modules/{flags,health,audit}/tests/contract.rs`.
- `billing`: Plan/Entitlement overrides (admin routes), expiry job `end-expired-overrides`, job failures count as `job_error`.
- `admin`: flags, audit and health routes.
- Admin portal: `/flags`, `/audit`, `/health` pages and a "Plan and Entitlements" section in the Workspace drawer (en + vi).

### Ownership decision: overrides live in `billing`

`billing` owns Plans and Entitlements, so it owns overrides too. It exposes admin routes guarded by `AdminUser` itself. No service-to-service hop, no internal token, and the change, its audit entry and the event come from one place. The admin portal calls billing directly (`VITE_BILLING_API_URL`, same origin as the admin API behind the edge Worker).

| Route (`billing`) | Does |
|---|---|
| `GET /billing/admin/workspaces/{id}` | the `GET /billing` body + `plan_entitlements` (before limit/feature overrides) + `overrides: [{target, value, reason, set_by{id,email}, set_at, expires_at}]`; 404 `not_found` = no Plan yet |
| `POST /billing/admin/workspaces/{id}/overrides` | `{target, value, reason, expires_at?}`; `value: null` clears. Returns the same view |

- Targets: `plan` (value = Plan id), `limit.<wabas\|phone_numbers\|monitored_spend_usd\|history_days\|llm_lints_per_month\|members>` (number, `"unlimited"`, `"custom"`), `feature.<feature id>` (bool).
- Errors (400): `invalid_override`, `reason_required`, `reason_too_long` (> 500 chars), `invalid_expiry` (not in the future).
- Rules:
  - A Plan override replaces the effective Plan, also during a trial.
  - Limit and feature overrides then replace single values.
  - One override per target.
  - Expiry is computed on read; the job only records and announces it.
- Each change:
  - The state and the audit entry are written in one transaction (`AuditLog::stage`).
  - Then `entitlements.changed` is published, with new reasons `override_changed` / `override_expired`. The publish is best effort: if it fails, the error is logged and the next change re-announces the full snapshot.
- `changed_at` now only moves forward (at least +1 s per change), so two changes in the same second get different event ids.
- Clearing a missing override is a no-op: no event, no audit entry.

### Admin API additions (`admin`)

| Route | Does |
|---|---|
| `GET /admin/flags` | `{items:[{name, global:{enabled,updated_at,updated_by}\|null, workspaces:[{workspace_id,...}]}]}` |
| `PUT /admin/flags/{name}` | `{workspace_id?, enabled: bool\|null, reason?}` -> that flag; 400 `invalid_flag`; audited as `flag.set` / `flag.cleared` |
| `GET /admin/audit` | `?workspace_id=&limit=&cursor=`, newest first, `{items, next_cursor}`; entries `{id, at, actor{id,email}, action, target, workspace_id, before, after, reason}` (actor `system` = automatic) |
| `GET /admin/health` | `?days=1..31` (default 7): `{days:[{day, counters}], counters:[known first, then others], aws_free_tier:{status:"not_connected", services:[]}}` |

`admin::config::Config` has a new field, `clock`. CORS: admin allows `PUT`, billing allows `POST`. Billing's default CORS origins now also include `http://localhost:5173`.

### How to read a feature flag (any domain)

```rust
let flags = infra_flags::Flags::new(db.clone());        // composition root, once per Lambda
flags.enabled("new_dashboard", Some(workspace_id)).await // bool
```
- The Workspace value wins over the global one. A flag that was never set is off. A read error counts as off and is logged.
- Values are cached in-process for 30 s (`with_ttl(Duration::ZERO)` in tests).
- Two gets by key per cache miss.
- Wrap it behind your own domain port; domain code never names `infra_*`.

### How to count a health event (any domain)

```rust
let health = infra_health::HealthCounters::new(db.clone(), clock.clone());
health.incr(infra_health::counters::DEAD_LETTER, 1).await; // or DELIVERY_FAILED, JOB_ERROR, POLL_ERROR, EVENT_ERROR
health.incr("ingest.poll_error", 1).await;                 // domain-scoped name, [a-z0-9_.], <= 64 chars
```
- Best effort: errors are only logged.
- One atomic add per call.
- Rows are kept per UTC day for 90 days.
- Names not in `counters::ALL` still show on the page, after the known ones.

### Tests
- Seam 1:
  - `billing/tests/overrides.rs`: applied on read; event and audit entry; limit/feature on top of the Plan; clear; expiry on read plus the job (idempotent, `system` actor); unique event ids; validation; 404; 401/403.
  - `admin/tests/flags.rs`: global and per-Workspace values, seen through `infra_flags::Flags`; clear; audit and paging; validation; auth.
  - `admin/tests/health.rs`: counters per day through the shared helper; known names first; free-tier placeholder; `days` validation.
- Seam 3: contract suites of the 3 modules.
- Frontend:
  - Vitest `admin/src/ops.test.tsx`: override with required reason, remove, no Plan yet, flags, audit filter, health in vi.
  - Playwright `admin/e2e/ops.spec.ts`: en + vi; override then audit, flags, health, 375 px.

### Open
- **AWS free tier:** the health page has a placeholder only (`status: not_connected`). Real numbers need read access to CloudWatch metrics and the Free Tier API (`freetier:GetFreeTierUsage`, free) later. Do not use Cost Explorer: it costs $0.01 per request.
- **Pulumi (ticket 16):**
  - `billing` needs an hourly Scheduler with input `{"schedule":"end-expired-overrides"}`.
  - `billing` needs the second index slot (GSI2) for `overrides_by_expiry`.
  - `admin` needs read/write table access, because it writes flags and the audit log.
- **Edge Worker (17):** must route `/billing/admin/*` to `billing`, and must allow the admin origin there.
- **Auth (ticket 43):** the admin portal now also calls billing with the same bearer token. If own auth moves to cookies, `lib/api.ts` `request()` needs `credentials: "include"`, and billing CORS needs to allow credentials.
- **Flag writes are not atomic with their audit entry:** the flag is written first, then the audit entry. Overrides are atomic. `FlagStore` could get a `stage()` like `AuditLog` if this matters.
- **Same-second audit entries:** they sort by random id. The UI shows newest first by second.
- **Single partitions:** flags list, audit "all" and `overrides_by_expiry` each use one index partition. That is fine at MVP volume.
- **Other counters:** only `billing` reports `job_error` so far. Ingest, notifier and polling tickets should call `HealthCounters::incr` on dead letters, failed deliveries and poll errors.
- **Translations:** the agent wrote the Vietnamese strings. They need a native review.
