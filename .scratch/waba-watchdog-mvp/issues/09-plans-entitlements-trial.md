# 09 — Plans, Entitlements and 14-day Pro trial

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Every new Workspace starts a 14-day Pro trial without a card and falls back to Free; the app shows the current Plan, trial days left and Entitlement usage. Exceeding an Entitlement only shows an upgrade prompt, never stops anything.

**Blocked by:** 07

**Status:** done

- [x] `billing` Lambda with Plan catalog (Free, Starter, Pro, Agency; Scale/Enterprise as contact-only) and Entitlements per Plan per spec
- [x] `payments` module trait (Paddle impl comes in 10)
- [x] Trial starts at Workspace creation; scheduled job ends it and moves to Free
- [x] Entitlement read API used by other domains; publishes Entitlement-changed events
- [x] App: plan badge, trial banner, usage vs limits, upgrade prompts (all locales)
- [x] Seam-1 tests incl. trial expiry with fake clock

## Comments

> **Superseded in parts (2026-12-27, code review SP-10).** The text below is history; where it differs, this note and the code win.
> - The internal read route `GET /billing/internal/workspaces/{id}` and secret `internal_api_token` were removed: other domains keep a local copy from `entitlements.changed` (`backend/CLAUDE.md`, "Plans and Entitlements"); `backend/features/billing/tests/api.rs` checks the route is 404.


**Done (agent).** Built:
- New crates: `infra-clock`, `infra-payments`, and the feature `billing` (port 8083, `make dev-billing`).
- `infra-runtime` now has `on_schedule`.
- `workspace` now publishes `workspace.created`.
- Shared schemas: `shared_entities::{entitlements, workspace}`.
- App: Plan badge, trial banner, `/plan` page.
- Catalog parity check between the backend and the app.

### Plan catalog
- Source: `billing::domain::entities::plan::catalog()`, with `TRIAL_DAYS = 14`, `TRIAL_PLAN = Pro`, `DEFAULT_PLAN = Free`. Scale and Enterprise are `contact_only`.
- Limits: `wabas`, `phone_numbers`, `monitored_spend_usd` (monthly band), `history_days`, `llm_lints_per_month`, `members`. Each value is a number, `"unlimited"` or `"custom"`.
- Features: snake_case ids, the same as `@waba/plans` `FeatureId`.
- Parity: `frontend/shared/plans/catalog.json` is generated from the TS catalog (`pnpm --filter @waba/plans export:catalog`).
  - A Vitest test fails when the JSON is stale.
  - `backend/features/billing/tests/catalog.rs` fails when the Rust catalog differs from the JSON. So a Plan change must edit both catalogs and regenerate the JSON.

### Trial (decision: eager + lazy, both idempotent)
- **Eager:** `workspace` publishes `workspace.created` after a Workspace is provisioned.
  - Payload `{workspace_id, owner_user_id, created_at}`, id `workspace.created:<ws>`.
  - Best effort: a publish failure is only logged.
  - `billing` subscribes over SNS and starts the trial with `put_if_absent`.
  - A redelivery re-announces the current state with the same event id, so a lost publish gets repaired.
- **Lazy:** `GET /billing` starts the trial if no record exists. This covers a late or lost event and local dev, where no bus connects the Lambdas.
- Either way the trial runs from the Workspace `created_at`, not from the first read.
- **Expiry:**
  - Every read computes it from the clock, so a late job never gives extra Pro days.
  - The schedule `end-expired-trials` records the end (base Plan, Free) and publishes `trial_ended`.
  - It publishes first, then saves, so a re-run gives the same event id.
  - It reads the sparse index `trials_by_end`: one partition, 25 per page.

### Entitlement API for other domains
- **Never depend on the `billing` crate.** Use `shared_entities::entitlements`: `PlanId`, `Limit` (`exceeded_by`), `Limits`, `Feature`, `Entitlements::has`, `EntitlementsChanged`.
- **Event `entitlements.changed`** (version 1, scoped to the Workspace):
  - Full snapshot: `{workspace_id, plan, base_plan, trial_ends_at?, reason: trial_started|trial_ended|plan_changed, entitlements, changed_at}`.
  - Id `entitlements.changed:<ws>:<changed_at>`. Keep the latest by `changed_at`.
- **Internal read:** `GET /billing/internal/workspaces/{id}` with header `x-internal-token`. *(Superseded, see the note under Comments.)*
  - The token is secret `internal_api_token` (env `INTERNAL_API_TOKEN` / SSM). When it is unset the route always answers 401.
  - Answers with the same body as the user route. 404 `not_found` means the Workspace has no Plan yet; treat it as Free.
- **User route:** `GET /billing` (bearer token). Body:
  - `{workspace_id, plan, base_plan, trial{plan, started_at, ends_at, days_left}|null, trial_ended_at, entitlements, usage{period, wabas, phone_numbers, monitored_spend_usd, llm_lints, members}, over_limit{...}, any_over_limit}`.
  - It resolves the caller's Workspace by forwarding the bearer token to the workspace API (`WORKSPACE_API_URL`, default `:8082`).
  - Errors: 401/403 codes from `workspace` are passed on; the workspace API being down gives 503 `billing_unavailable`.
- **Over limit is a flag only.** Nothing blocks monitoring or Alerts.
- **Usage storage:** `UsageGaugesRow` (`billing_usage_gauges`) and `MonthlyUsageRow` (`billing_usage_month`, `YYYY-MM` UTC). Missing rows read as 0, and Members as 1 (the owner).
  - Nothing writes these rows yet. The tickets that connect WABAs (20), estimate spend (28/29) and run Lints (35/36) must report their usage, preferably by event that `billing` consumes.

### Clock and schedules
- **`infra-clock`:** `Clock::now()` returns Unix seconds. `SystemClock` is the default; `FakeClock` (feature `fake`: `at`, `set`, `advance`) is for tests. Use cases take `now: i64`.
- **`infra_runtime::App::on_schedule(Arc<dyn ScheduleHandler>)`** accepts two Lambda payloads:
  - EventBridge Scheduler target input `{"schedule":"<job>"}`.
  - A rule `Scheduled Event`, where the job is the rule name.
  - Test helper: `testing::schedule_event`. Usage is documented in `backend/CLAUDE.md`.

### Payments port (`infra-payments`)
- Trait `PaymentProvider`:
  - `create_checkout(CheckoutRequest{workspace_id, plan, cycle, quantity, customer_email, customer_id?, discount_code?, locale, return_url}) -> Checkout{id, url}`
  - `customer_portal(&CustomerId) -> PortalSession{url}`
  - `get_subscription(&SubscriptionId) -> Option<Subscription>`
  - `verify_webhook(&WebhookRequest{signature, body}) -> WebhookEvent{id, event_type, occurred_at, subscription?}`
- Errors: `Invalid`, `NotFound`, `InvalidSignature`, `Malformed`, `Backend`.
- Fake: `MemoryPayments` (`put_subscription`, `checkouts`, `signed_webhook`). Contract suite: `shared/modules/payments/tests/contract.rs`.
- Ticket 10: add the `paddle` feature and run the same contract against wiremock, then set `base_plan` with reason `plan_changed`.

### App
- Billing data: `useBilling()` (`lib/billing.tsx`). A billing failure never blocks the app.
- UI:
  - The header badge links to `/plan`.
  - The trial banner shows days left with ICU plurals and turns to a warning at 3 days or fewer.
  - `/plan` shows the current Plan, usage meters, included features and an over-limit upgrade prompt.
- Upgrade/compare links go to the landing `#pricing` until ticket 10 adds checkout.
- Env: `NEXT_PUBLIC_BILLING_API_URL` (falls back to `NEXT_PUBLIC_API_URL`, then `http://localhost:8083`) and `NEXT_PUBLIC_SITE_URL`.
- Tests:
  - MSW `setBilling`/`failBilling` fixtures.
  - Vitest `plan-status.test.tsx`.
  - Playwright `e2e/plan.spec.ts` covers all 6 locales, plus `/plan` in the smoke suite.

### Open
- **Pulumi (ticket 16):**
  - Create the `billing` Lambda with env `WORKSPACE_API_URL`, `EVENT_BUS_TOPIC_ARN` and SSM `internal_api_token`.
  - Add an SNS subscription with filter `{"event_type":["workspace.created"]}` and a DLQ.
  - Add an hourly Scheduler with input `{"schedule":"end-expired-trials"}`.
  - Grant `sns:Publish` to `workspace` and `billing`.
- **Extra hop:** `GET /billing` makes one HTTP call to `workspace` per request. Revisit with the edge Worker (17), for example by passing a verified Workspace id.
- **Single index partition:** `trials_by_end` uses one partition (`running`). That is fine at MVP volume.
- **Spend prompt timing:** the pricing research suggests prompting about spend only after 2 months in a row over the band. Today the flag is per month; the app shows the prompt immediately.
- **Months are UTC:** monthly usage periods are UTC, not the Workspace time zone.
- **Translation review:** the agent wrote the translations, so they need a native review. id and vi keep the landing's word for "Plan" ("paket" / "gói"). zh-CN uses 方案.
