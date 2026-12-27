# 23 — First Alert end to end: Reclassification by email with Playbook

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** When a Reclassification is detected, an Alert opens, is emailed to the owner in their language, and appears on the Alerts page with its Playbook (what happened, why it matters, next steps with deep links); the user can acknowledge and resolve it.

**Blocked by:** 22, 05

**Status:** done

- [x] `alerts` Lambda consumes signals, creates Alerts (open/acknowledged/resolved), dedupes repeated signals
- [x] Outbox-based delivery to email Channel
- [x] Alerts page with filters and history; Playbook per Alert type with deep links to Template detail
- [x] Texts localized via backend i18n
- [x] Seam-1 tests: signal in → Alert stored + email sent via fake

## Comments

- Done (agent). New crate `backend/features/alerts` (port 8088), domain `alerts` in `deployment/src/domains.ts`, edge route `/alerts`, flag `alerts` (basic, default on).
- Dedupe: one Alert per signal id (`alert_signal`, 7 d) and one active Alert per type + Template (`alert_active`); the same fact again joins it (`repeats`), another target Category or an Applied Reclassification supersedes it.
- Outbox: Alert + one `alert_delivery` row per Channel in one transaction; first attempt inline, retries by schedule `deliver-alerts` (5 min), claim with a 120 s lease, backoff 1 m..6 h, 6 attempts, then `failed` + health `delivery_failed`. Resolved Alerts are skipped.
- Channels: `ChannelKind` (email, slack, discord, telegram), `Channel { id, kind, locale override }`, `ChannelDirectory` + `route()`; now one implicit `owner-email` Channel. Ticket 25 plugs in here.
- Deviation: a signal with `first_seen` (found at connect / first poll) opens the Alert in the app but sends no email (flood guard).
- Texts (title, summary, Playbook) are rendered by the backend catalog, in the recipient language for email and in `?locale=` for the app.
- Gap: Playbook content lives in the Fluent catalog; admin editing is later work.
