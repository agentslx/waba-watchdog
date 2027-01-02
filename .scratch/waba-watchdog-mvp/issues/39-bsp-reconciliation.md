# 39 — BSP Reconciliation

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A BSP user uploads their BSP invoice (CSV) or types totals in a guided form and sees the gap vs Meta's own prices by Category and Market, exposing markup.

**Blocked by:** 31

**Status:** done

- [x] Guided upload/form with step-by-step help (all locales)
- [x] Comparison against Meta-Reported Spend and Rate Card
- [x] Clear explanation of gaps and data limits
- [x] Seam-1 tests

## Comments

**Decisions (agent):**

1. **Meta-Reported Spend gains a Category/Market split on the same day row.**
   `meta_reported_spend` rows now carry `breakdown: [{market, category, volume, cost_micros}]`
   in the same item (serde default for old rows), aggregated from `pricing_analytics`
   points in `poll_pricing` (`country -> Market` through the Rate Card map, normalized
   Category or `unknown`). One item per WABA/day/currency is unchanged, so the poll
   transaction size and watermark semantics from ticket 31 stay the same.
2. **Wire API** (`spend` Lambda, feature flag `bsp_reconciliation`, flag off = 403
   `feature_disabled`, Workspace scoped):
   - `POST /spend/bsp-reconciliation` `{period, currency, csv?}` or `{period, currency, rows?}`
     (exactly one) -> 201 `{submission, rows}`. Rows carry `category`, optional `market`,
     `volume`, `amount_micros`. `period` is a UTC month `YYYY-MM`; `currency` is ISO 4217.
     Invalid input is 400 `{"code":"invalid_invoice","line":n,"problem":"..."}` (line 0 =
     whole submission / typed row); malformed or both/neither fields is 400 `invalid_body`.
   - `GET /spend/bsp-reconciliation` -> latest stored submission comparison, or 404
     `not_found`; `GET /spend/bsp-reconciliation/{id}` -> that submission, Workspace scoped.
   - Stored in `bsp_invoice` under the Workspace partition (`workspace_id`, id
     `<created_at padded>-<uuid>`), with `created_by` and `created_at`.
3. **CSV format** (documented in `domain/entities/bsp_invoice.rs`): UTF-8, optional BOM,
   `#` comments and blank lines ignored, quoted fields allowed, max 128 KiB, max 500 rows.
   Header `category,market,volume,amount` or `category,volume,amount` (Market column
   optional); `market` empty or `*` = combined all-Market total. `category` is
   `Marketing`, `Utility`, `Authentication` or `Service` (any case). `volume` is a
   non-negative integer; `amount` is a non-negative decimal with at most 6 decimals ->
   micros. Duplicate Category+Market rows are refused.
4. **Comparison rules.** Each invoice row is matched to Meta-Reported Spend slices by
   Category (and Market when the row has one). States: `compared`, `cost_not_returned`
   (volume present, cost absent), `no_data`, `fx_unavailable` (multi-currency without a
   rate); Meta volume is always shown with `volume_gap`. Rate Card estimate uses the
   version effective at 00:00 UTC on the first day of the period and volume x list rate
   for the row's Market; states `estimated`, `unknown_market` (no Market given / not in
   the card), `no_rate` (empty cell or Service, which has no Rate Card column),
   `no_rate_card`. Gaps are `invoice - reference` as micros and as a fraction of the
   reference; gaps are `null` when a needed FX rate is missing. Currency conversion uses
   the daily FX row for the period's last day (or latest earlier) via ticket 30. When no
   rate exists, amounts stay in their original currency and no gap is calculated.
5. **Frontend** (`/spend/reconciliation`, linked from the Estimated Spend dashboard,
   hidden when flag `=== false`): three guided steps (period/currency/entry mode ->
   CSV upload or typed rows -> comparison table with column explanation, data limits,
   honest states, FX notes and advisory-only copy), all 6 locales. A 403
   `feature_disabled` shows the not-available state. Added to smoke `PAGES`.

**Review fixes (agent):**

- **POST is owner-only (F2).** `POST /spend/bsp-reconciliation` now requires the Workspace
  owner (other members get 403 `forbidden`); both `GET` routes stay open to any member. The
  frontend mock mirrors the owner check.
- **International Authentication folds into Authentication (F3).** Meta-Reported Spend slices
  with `authentication_international` are folded into the invoice's Authentication row during
  comparison (volume and cost aggregate together), because BSP invoices have one Authentication
  Category and no matching international row.
- **Other review fixes.** Gap amount renders when the percent is undefined (zero reference),
  boundary-day disclosure added to `explain.limits` in all 6 locales, `volume_gap` rendered
  beside Meta volume, legacy meta rows without breakdown tested, body limit widened for JSON
  escaping (6x cap + 4096), exclusivity checked before field validation, Rate Card
  multiplication overflow reports `overflow` (unpriced) instead of clamping, and the
  merge-by-market-name comment added.

**Files:**

- `backend/features/spend/src/domain/entities/meta_spend.rs`
- `backend/features/spend/src/domain/entities/bsp_invoice.rs` (new)
- `backend/features/spend/src/domain/entities/rate_card.rs` (`fields` crate-visible)
- `backend/features/spend/src/domain/repositories.rs`
- `backend/features/spend/src/domain/usecases/poll_pricing.rs`
- `backend/features/spend/src/domain/usecases/bsp_reconciliation.rs` (new)
- `backend/features/spend/src/data/pricing_store.rs`
- `backend/features/spend/src/data/bsp_store.rs` (new)
- `backend/features/spend/src/domain/mod.rs`, `data/mod.rs`, `lib.rs`
- `backend/features/spend/src/presentation/lambda_handler.rs`, `schemas.rs`
- `backend/features/spend/Cargo.toml`, `backend/Cargo.lock`
- `backend/features/spend/tests/bsp_reconciliation.rs` (new), `polling_spend.rs`, `spend_api.rs`
- `deployment/src/domains.ts`, `deployment/test/backend.test.ts`
- `frontend/app/src/lib/spend-api.ts`, `frontend/app/src/lib/features.tsx`
- `frontend/app/src/components/bsp-reconciliation.tsx` (new), `spend-dashboard.tsx`
- `frontend/app/src/app/[locale]/(app)/spend/reconciliation/page.tsx` (new)
- `frontend/app/test/mock-api.ts`
- `frontend/app/src/components/bsp-reconciliation.test.tsx` (new)
- `frontend/app/e2e/smoke.spec.ts`
- `frontend/shared/i18n/messages/app/{en,es-419,pt-BR,id,zh-CN,vi}.json`

**Verification:**

- `cd backend && cargo test -p spend` (all passed; `bsp_reconciliation`: 9 passed)
- `make lint` (fmt, clippy `-D warnings`, layer self-test and layer check passed)
- `cd frontend && pnpm i18n:check` (catalogs OK: app, landing, legal, admin)
- `cd frontend && pnpm --filter @waba/app typecheck` and `lint` passed
- `cd frontend && pnpm --filter @waba/app test src/components/bsp-reconciliation.test.tsx src/components/spend-dashboard.test.tsx` (12 passed)
- `cd deployment && pnpm test` (57 passed)

**Open items / later:**

- Old `meta_reported_spend` rows written before this ticket have no Category/Market breakdown and
  show `no_data` in BSP Reconciliation until new `pricing_analytics` polls fill them in.
- Meta-Reported Spend breakdown uses the Rate Card country -> Market map effective at point time;
  unknown countries/categories stay in `unknown` and do not match invoice rows.
- Invoice period is a UTC month while ticket 31 stores Meta-Reported Spend by Workspace-local date;
  in non-UTC Workspaces boundary days can fall on the neighbouring month.
- Service has no Rate Card column, so Service rows always show `no_rate` (the free tier cannot be
  estimated without per-Phone-Number volume).
- Meta-Reported Spend for polling-only WABAs currently charges Service at the Utility rate in
  Estimated Spend; BSP Reconciliation compares the invoice only against Meta-Reported Spend slices
  and leaves the Rate Card estimate unpriced for Service.
