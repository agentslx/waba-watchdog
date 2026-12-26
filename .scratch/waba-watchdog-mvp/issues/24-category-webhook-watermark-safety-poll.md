# 24 — template_category_update webhook, Coverage Watermark and Safety Poll

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In Webhook mode, Meta's template_category_update events create the same Observations as polling (counted once), pollers skip data a webhook already covered, and a daily Safety Poll always runs to catch missed webhooks.

**Blocked by:** 22, 21

**Status:** ready-for-agent

- [ ] templates consumes category Observations from ingest; same natural key as poll → no duplicate Alerts
- [ ] Coverage Watermark per (WABA, data kind): source, covered-until, last event
- [ ] Routine polls skipped when covered; daily Safety Poll never skipped
- [ ] Seam-1 tests: webhook then poll → one Observation; missed webhook → caught by Safety Poll
