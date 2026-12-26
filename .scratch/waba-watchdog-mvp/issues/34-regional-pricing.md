# 34 — Regional pricing by monitored Phone Numbers

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Workspaces whose monitored Phone Numbers are in discounted regions see and pay regional prices (0 / -30 / -50% bands), with no monthly price under $15.

**Blocked by:** 10, 20

**Status:** ready-for-agent

- [ ] Country-to-band table; band chosen from monitored Phone Numbers' country codes
- [ ] Paddle prices per band; sub-\$15 discounted plans annual-only
- [ ] Pricing page shows the right band
- [ ] Seam-1 tests
