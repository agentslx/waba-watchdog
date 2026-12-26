# 32 — Budgets with 80% and 100% Alerts

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users set a daily Budget per Workspace or WABA in the Workspace Currency; Alerts fire at 80% and 100% of the Workspace's local day, once each per day.

**Blocked by:** 30, 23

**Status:** ready-for-agent

- [ ] Budget settings UI
- [ ] Evaluation on spend updates; once-per-day dedupe per threshold
- [ ] Playbook for Budget Alerts
- [ ] Seam-1 tests with fake clock across timezones (incl. +5:30)
