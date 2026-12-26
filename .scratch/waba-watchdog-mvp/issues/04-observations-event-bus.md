# 04 — Observations normalized from webhooks and published on the event bus

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Accepted webhook payloads are turned into Observations (message status, template category update, phone quality update, template quality update) with natural keys, deduplicated, and published to other domains through the event bus.

**Blocked by:** 03

**Status:** ready-for-agent

- [ ] `event-bus` module: in-memory impl (local/tests) and SNS impl with filter attributes, plus a contract suite
- [ ] Message status Observation deduped by (wamid, status) with conditional put; out-of-order and duplicate statuses each stored once
- [ ] template_category_update parsed into impending (correct_category) vs applied (previous_category may be missing) variants
- [ ] All Meta ids kept as strings (template ids beyond 53-bit safe)
- [ ] Unknown fields/entry types logged and ignored, not failing the webhook
- [ ] Seam-1 tests: signed payload in → published Observations out, duplicates produce no second publish
