# 29 — Estimated Spend from webhook statuses and spend dashboard

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In Webhook mode, each message is billed once on its first billable delivered/read status, and the user sees real-time Estimated Spend by day, WABA, Phone Number, Template, Market and Category, labelled 'estimate at list rate'.

**Blocked by:** 28, 21

**Status:** ready-for-agent

- [ ] Per-wamid billing state (35-day TTL): keeps pricing from any status, bills once on first delivered/read, never on sent → failed, handles read-without-delivered
- [ ] Supports post-2026-10-01 pricing type/subtype values; does not rely on `billable`
- [ ] Atomic counters keyed by Workspace local date and dimensions
- [ ] Spend dashboard (all locales)
- [ ] Seam-2 tests for the state machine (test-first); Seam-1 tests from status Observations
