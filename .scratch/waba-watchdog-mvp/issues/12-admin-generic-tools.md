# 12 — Admin: Plan overrides, feature flags, system health

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator can override a Workspace's Plan or Entitlements, toggle feature flags globally or per Workspace, and see a system health view (free-tier usage, dead-letter counts, failed deliveries, job errors).

**Blocked by:** 09, 08

**Status:** ready-for-agent

- [ ] Override Plan/Entitlements with reason and audit entry
- [ ] Feature flags readable by all domains; admin UI to toggle
- [ ] System health view with counters from domains and AWS usage where available
- [ ] Seam-1 tests for overrides and flags
