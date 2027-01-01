# 38 — Per-template analytics opt-in and Reclassification cost impact

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** After explicit consent, the product enables Meta's per-template analytics and shows per-Template volume; each Reclassification shows its cost impact (volume × price gap).

**Blocked by:** 22, 29

**Status:** done

- [x] Consent step explains the permanent opt-in; nothing enabled without it
- [x] template_analytics poll (daily, batched ≤10 templates)
- [x] Cost impact on Template detail and Reclassification Alerts; works without opt-in using webhook data when present
- [x] Seam-1 tests

## Comments

**Decisions (agent, 2026-12-27):**

1. **Consent per WABA, recorded after Meta accepts.** `POST /templates/analytics/consents` (owner only) calls
   Meta's permanent `POST /{waba_id}?is_enabled_for_insights=true` first, then stores the consent row
   (who: id + email, when) with an audit entry (`template_analytics.consent`) in one transaction. The poller
   never calls Meta for a WABA without a stored consent. The settings UI shows each connected WABA and
   requires an explicit checkbox that says the opt-in is permanent before the confirm button enables.
2. **Poller lives in `templates`, daily at 02:00 UTC (`poll-template-analytics`).** It reads ingest's
   `connected_waba` / `meta_app_connection` rows (token opened with `cipher_master_keys`) like ticket 31's
   pricing poller. Batches are at most 10 Template ids (Meta's limit). Reads completed UTC days since the
   WABA's `coverage_watermark` (`template_analytics`), first run 30 days back. Volume rows are overwritten
   per `(Template, UTC day)` (idempotent), and the watermark advances only after every batch succeeds.
3. **Template volume for cost impact is the trailing 30 UTC days of delivered messages.** Source order:
   Meta `template_analytics` rows when present, else delivered `observation.message_status` webhooks that
   carried `message_template_id` (or `template_id`), else unknown. Webhook volume is deduped by `wamid`
   (35-day TTL). No volume, no previous Category, or no matching Rate Card rate = unknown (`null`), never
   guessed.
4. **Price gap across Markets is a range, not a guessed Market.** The active Rate Card (effective at the
   detection day) may have different gaps per Market. `cost_impact` carries `gap_min/max_micros` and
   `min/max_micros` (volume × gap) in the Rate Card currency. If a daily FX row at/before the day exists, it
   converts to the Workspace Currency and sets `converted: true` + `rate_date`; otherwise it stays in the
   Rate Card currency. Service has no Rate Card column, so it is unknown.
5. **Alerts get cost impact through `reclassification.detected`.** `ReclassificationDetected` and the stored
   Alert facts carry `cost_impact` (optional, old Alerts default to unknown). The rendered Alert summary,
   action webhook `facts` (omitted when unknown), API `AlertJson` and Alert detail page show it or the honest
   "Cost impact unknown / volume unknown" text. Template detail computes live volume + cost impact on each
   read (so later analytics data appears there).
6. **Webhook volume support required one additive Observation field.** `MessageStatus` gained optional
   `template_id` (parsed from `message_template_id` / `template_id` when present); existing payloads still
   decode (serde default). `templates` subscribes to `observation.message_status` and counts delivered
   statuses once per `wamid`.

**Files:**

- `backend/shared/entities/src/cost_impact.rs` (new pure cost-impact + price-gap + FX conversion),
  `reclassification.rs`, `observation.rs`
- `backend/shared/modules/meta-graph/src/lib.rs` + `fake.rs` (`enable_template_analytics`,
  `template_analytics`, fake opt-in/calls/points)
- `backend/features/templates`: `domain/entities/analytics.rs`,
  `domain/usecases/template_analytics.rs`, `data/analytics_impl.rs`,
  `data/datasources/analytics_datasource.rs`, `data/graph_analytics.rs`,
  `presentation/schedule_handler.rs`, template consent/detail routes, event handler, config, tests
  `tests/template_analytics.rs`
- `backend/features/alerts`: facts/renderer/schema/action-webhook + tests; backend Fluent locales 6
- `deployment/src/domains.ts` + `deployment/test/backend.test.ts` (tables, secret, schedule, subscription)
- `frontend/app`: `components/cost-impact.tsx`, `components/template-analytics-consent.tsx`,
  template/alert detail views, settings page, `templates-api.ts`, `alerts-api.ts`, mock API,
  tests; app i18n catalogs 6 locales

**Verification:**

- `cargo test -p templates -p ingest` (all passed, including 5 new `template_analytics` seam-1 tests)
- `cargo test -p alerts -p spend -p infra-meta-graph` (all passed)
- `make lint` (fmt + clippy `-D warnings` + layer check passed)
- `make deploy-test` (57 passed)
- `pnpm i18n:check` (catalogs OK for app/landing/legal/admin)
- `pnpm --filter @waba/app vitest run ...template-analytics-consent...template-monitor...alerts...` (22 passed)
- frontend lint + typecheck passed

**Open items / later:**

- Live Meta `template_analytics` JSON shape and `is_enabled_for_insights` response still need a live check;
  the client accepts flat and grouped data points.
- EU/Japan Messaging accounts do not support `template_analytics`; Meta will fail the poll and the
  watermark stays put (existing UI still shows the metadata error/retry), no special region detection yet.
- Alert cost impact is a point-in-time value from detection; later analytics volume updates the Template
  detail, not already-opened Alert facts.
- Price gap is a Market range because `template_analytics` has no per-country breakdown.
