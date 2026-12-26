# 31 — Polling-mode spend and daily estimate-vs-Meta check

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Polling-only WABAs get spend from Meta's pricing_analytics every 30 minutes (volume × Rate Card when Meta hides cost); Webhook WABAs get a daily comparison of Estimated Spend vs Meta-Reported Spend with accuracy shown.

**Blocked by:** 29, 24

**Status:** ready-for-agent

- [ ] pricing_analytics poll (HALF_HOUR granularity), watermark-aware
- [ ] Meta-Reported Spend stored (volume always, cost when returned)
- [ ] Daily reconcile for webhook WABAs; accuracy shown in dashboard
- [ ] Seam-1 tests with fake Meta analytics responses
