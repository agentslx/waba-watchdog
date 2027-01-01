# 31 — Polling-mode spend and daily estimate-vs-Meta check

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Polling-only WABAs get spend from Meta's pricing_analytics every 30 minutes (volume × Rate Card when Meta hides cost); Webhook WABAs get a daily comparison of Estimated Spend vs Meta-Reported Spend with accuracy shown.

**Blocked by:** 29, 24

**Status:** done

- [x] pricing_analytics poll (HALF_HOUR granularity), watermark-aware
- [x] Meta-Reported Spend stored (volume always, cost when returned)
- [x] Daily reconcile for webhook WABAs; accuracy shown in dashboard
- [x] Seam-1 tests with fake Meta analytics responses

## Comments

**Decisions (review fixes):**

1. **Polling Service volume is estimated at the Utility rate.** `pricing_analytics` has no `PHONE`
   dimension, so the per-Phone-Number monthly free Service tier cannot be computed for polled
   points. Meta's explicitly free pricing types (`FREE_CUSTOMER_SERVICE`, `FREE_ENTRY_POINT`) stay
   free; every other Service message in a Polling-only WABA is priced at the Utility rate. This is a
   documented limitation until analytics carries a PHONE dimension.
2. **A single half-hour chunk that permanently exceeds 100 transaction items blocks that WABA's
   pricing watermark.** ADR-0002 caps one transaction at 100 writes. The poller reports the WABA
   target `Failed` and leaves its watermark unchanged, so it retries every run and never advances
   until that half-hour's distinct markets/categories shrink below the cap (or the cap is
   revisited). This is a documented limitation.
3. **Push-mode reconcile keeps its own coverage watermark kind (`pricing_analytics_reconcile`).**
   The `pricing_analytics`/`poll` mark means the poller priced Estimated Spend counters up to that
   time, so webhook status billing skips statuses strictly below it to avoid double billing after
   Polling -> Webhook. A webhook-only WABA's daily Meta reconcile writes the separate kind, so it
   never suppresses valid webhook status billing.

**Done (agent).**

- Meta Graph: `GraphClient::pricing_analytics` calls
  `fields=pricing_analytics.start(..).end(..).granularity(HALF_HOUR).dimensions(PRICING_CATEGORY,PRICING_TYPE,COUNTRY)`
  and parses `data[].data_points[]` (volume always, cost in micros only when returned).
  `FakeMeta` answers these calls and records each call's window; `FakeWaba::pricing_points` sets the fake data.
- Polling (`spend`, schedule `poll-pricing-analytics`, `rate(30 minutes)`):
  - Polling-only WABAs: window `[watermark, floor_half_hour(now))`; covered windows are skipped via
    `coverage_watermark` (kind `pricing_analytics`, writer `poll`). Meta volume is stored as
    Meta-Reported Spend (`meta_reported_spend`, one row per Workspace + WABA + local date + currency) and
    also priced with the existing `price_message` engine into Estimated Spend counters (`spend_day`, dimensions
    total/waba/market/category). Unknown country/category -> unpriced; free entry point / free customer service -> free;
    paid Service uses the Utility rate. A Meta error leaves the watermark unchanged.
  - Push-mode WABAs (Webhook, Tech Provider): reconcile once per UTC day (`end = start of today UTC`,
    watermark = previous end); they store Meta-Reported Spend only and get no poller Estimated Spend writes.
  - Writes of Meta-Reported Spend, Estimated Spend counters and the watermark happen in one transaction.
- Reconcile: `GET /spend/reconcile?from&to` (AuthUser) returns per date + currency rows with estimated totals,
  Meta volume/cost (when present), `accuracy = estimated_micros / meta_cost_micros`, `gap_micros` and
  `volume_gap`. Honest states: `no_meta_data`, `cost_not_returned`; both leave accuracy/gap null.
- Frontend: "Meta vs estimate" section in `spend-dashboard.tsx` with per-day comparison + accuracy, all 6 locales,
  `spend-api.ts` decoder/client, mock API handler and extended Vitest/e2e specs.
- Deployment: `spend` gets read on `meta_app_connection`/`connected_waba`, readwrite on
  `coverage_watermark`/`meta_reported_spend`, secret `cipher_master_keys`, and the 30-minute schedule.
- Tests: spend seam-1 `tests/polling_spend.rs` (5: fixed volumes/costs, cost hidden, polling vs webhook windows,
  failed poll retries, route auth/validation), meta-graph client pricing_analytics test, spend app Vitest 243
  passed, deployment 57 passed.

Not done / later:
- Reconcile joins on `(date, currency)`; cross-currency comparison waits for ticket 30 FX conversion.
- `pricing_analytics` request omits `PHONE` and `TIER` dimensions (no phone breakdown for polling WABAs; list rates
  ignore tiers). Live Meta latency/real payload not checked here.
