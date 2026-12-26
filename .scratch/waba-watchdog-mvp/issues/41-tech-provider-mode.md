# 41 — Tech Provider mode

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Behind a feature flag, a user connects through Meta's one-click signup as a Tech Provider and the WABA joins the same monitoring as other Data Modes.

**Blocked by:** 20, 12

**Status:** ready-for-agent

- [ ] Embedded signup flow and token exchange
- [ ] Data Mode = Tech Provider feeds the same Observations
- [ ] Feature flag off by default; documented Meta prerequisites (business verification, App Review)
- [ ] Seam-1 tests with fake Meta
