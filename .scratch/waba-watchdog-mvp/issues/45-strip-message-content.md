# 45 — Never store message content from webhooks

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The Privacy Policy promises we never store message content. Raw webhook payloads (30-day store) and Observations must keep only metadata: ids, statuses, timestamps, pricing, errors, categories, quality. Inbound message bodies, media, captions, contacts, locations, interactive replies and profile names are removed before anything is written or published.

**Blocked by:** 04

**Status:** ready-for-agent

- [ ] Allow-list sanitizer applied in `ingest` after signature check and before raw store, dedupe hash input stays the original raw body
- [ ] Sanitized raw payload keeps structure needed for debugging/replay of statuses and template/quality events
- [ ] Fixtures with inbound text/media/contacts prove content is gone from stored state and published events
- [ ] Note in Privacy/Comments: what metadata is kept
