# 27 — Quality Rating monitoring

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Phone Number Quality Rating is polled hourly and updated in real time from webhooks; any downgrade raises an Alert that auto-resolves when the rating recovers.

**Blocked by:** 23, 21

**Status:** ready-for-agent

- [ ] Hourly poll + phone_number_quality_update Observations, deduped, watermark-aware
- [ ] Downgrade Alert with Playbook; auto-resolve on recovery
- [ ] Quality shown per Phone Number
- [ ] Seam-1 tests
