# 29 — Estimated Spend from webhook statuses and spend dashboard

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In Webhook mode, each message is billed once on its first billable delivered/read status, and the user sees real-time Estimated Spend by day, WABA, Phone Number, Template, Market and Category, labelled 'estimate at list rate'.

**Blocked by:** 28, 21

**Status:** done

- [x] Per-wamid billing state (35-day TTL): keeps pricing from any status, bills once on first delivered/read, never on sent → failed, handles read-without-delivered
- [x] Supports post-2026-10-01 pricing type/subtype values; does not rely on `billable`
- [x] Atomic counters keyed by Workspace local date and dimensions
- [x] Spend dashboard (all locales)
- [x] Seam-2 tests for the state machine (test-first); Seam-1 tests from status Observations

## Comments

Decisions (2026-12-27):

1. **Billability** comes from `pricing.type` / `subtype`, never `billable`. Only `free_entry_point` (in `type` or `subtype`, case/`-`/`_` tolerant) is non-billable-free. Everything else goes to `price_message`, which already decides the Service 1,000/month free tier (`free_customer_service` + `free_tier` therefore lands on `Price::Free` via our own counter). Unknown or missing `type` is billable (an honest `Unpriced` if the Category is unknown). The free-value list is a named constant (`FREE_VALUE_TYPES`) so it is easy to extend.
2. **Rate Card version timestamp** (`MessageToPrice.at`): the earliest status timestamp seen for that `wamid` (`first_seen_at`), so `sent -> delivered` uses the sent time and read-without-delivered still works.
3. **Atomicity**: one read (billing state, service counter) -> `price_message` -> one `Transaction` (conditional state write + service-counter add + day-counter writes). A lost race aborts the whole transaction, so there is no double-billing and no counter drift. The only accepted drift is at the exact 1,000 Service boundary under concurrency (fine for an estimate).
4. **Once billed, the outcome is final** (bill once). A late-arriving `sent` with pricing after an unpriced bill stays unpriced. This is a documented limitation.
5. **Template breakdown deferred**: `MessageStatus` Observations carry no template info and Meta `statuses[]` payloads do not include it. This ticket ships day / WABA / Phone Number / Market / Category; the Template dimension needs an ingest/Observation schema change in a later ticket. This is a deviation from the spec's full breakdown list.
6. **Service month stays UTC** (ticket 28's open point, unchanged). Counter scope: per Workspace + `phone_number_id`. A Service message with no `phone_number_id` is treated as past the free tier (Utility rate), never silently free.
7. **Money**: counters store original-currency micros (rate-card currency, per Market). No FX in this ticket (ticket 30). Counter items are keyed per currency so adds never mix currencies.
8. **No feature flag** for spend: it is core product, like the Rate Card routes; nothing is added to `flag_catalog`.
9. **Currency of rows without a rate-card currency**: `Free`, `NotBillable` and `Unpriced` day rows use the Workspace currency. A mid-month Workspace currency change splits those rows across two currencies; priced rows keep the rate-card currency.
