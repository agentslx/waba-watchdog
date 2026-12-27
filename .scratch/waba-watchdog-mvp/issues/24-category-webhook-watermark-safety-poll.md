# 24 — template_category_update webhook, Coverage Watermark and Safety Poll

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In Webhook mode, Meta's template_category_update events create the same Observations as polling (counted once), pollers skip data a webhook already covered, and a daily Safety Poll always runs to catch missed webhooks.

**Blocked by:** 22, 21

**Status:** done

- [x] templates consumes category Observations from ingest; same natural key as poll → no duplicate Alerts
- [x] Coverage Watermark per (WABA, data kind): source, covered-until, last event
- [x] Routine polls skipped when covered; daily Safety Poll never skipped
- [x] Seam-1 tests: webhook then poll → one Observation; missed webhook → caught by Safety Poll

## Comments

**Done (agent).**

- Webhook field: `template_category_update` (already parsed in ingest since ticket 04: impending = `new_category` + `correct_category` + `category_update_timestamp`; applied = `new_category` + `previous_category?`). `templates` now also subscribes `observation.template_category_update` and maps it to the same `ObservedTemplate` as a poll (`ObservedTemplate::from_category_update` / `from_state`), so one detection, one `template_observation` key `(template_id, category, correct_category)`, one revision, one `reclassification.detected` (same event id rule) whichever source is first. A webhook reading has no status/content (kept as stored); empty name keeps the stored name. Older readings than the stored one are ignored (existing rule).
- Coverage Watermark: `ingest` table `coverage_watermark`, key (WABA, `<kind>#<writer>`), writers `push` (webhook receive, after publish + mark, best effort; source `webhook` | `tech_provider`, `at` = arrival, `last_event_at` = Meta entry time) and `poll` (every successful Template poll, after publish). Watermark = later mark (source, covered-until) + last pushed event. Kind now: `template_category`. Removed with the connection.
- Skip rule (`coverage_watermark::poll_needed`, Seam 2 `ingest/tests/coverage_watermark.rs` 12): `poll-templates` = Safety Poll, never skipped. `poll-templates-month-end` = routine: skip a WABA only if mode receives push AND Meta pushed `template_category` for it at least once (field subscribed) AND push health `healthy` with subscription `subscribed` or none AND watermark <= 26 h old. Else poll. Report/log `covered`.
- Tests: ingest Seam 2 `coverage_watermark.rs`, Seam 1 `safety_poll.rs` (webhook once + mark, routine skip + Safety Poll, missed webhook caught, Polling / no category event / old watermark / bad signature still poll, Tech Provider, removal); templates Seam 2 `category_webhook_merge.rs`, Seam 1 `category_webhook.rs` (webhook then poll = one Observation + one signal; Safety-Poll-only fact; flag off).
- Deploy: ingest table grant `coverage_watermark`; templates subscribes `observation.template_category_update`.

Not done / later:
- `message_template_status_update` is not in the spec field list: not parsed (status comes from polls). Would need a "status only" reading.
- Live checks: real `template_category_update` payloads (fixtures follow Meta docs; is `category_update_timestamp` sent, entry `time` units); whether `message_templates` returns `correct_category` (if not, a Safety Poll reading clears a webhook's Impending flag; no extra signal, but the flagged view loses it).
- Webhook mode: if the user never subscribed `template_category_update` in their app, routine polls keep running (by design: no proof of coverage).
