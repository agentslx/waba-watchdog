# 38 — Per-template analytics opt-in and Reclassification cost impact

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** After explicit consent, the product enables Meta's per-template analytics and shows per-Template volume; each Reclassification shows its cost impact (volume × price gap).

**Blocked by:** 22, 29

**Status:** ready-for-agent

- [ ] Consent step explains the permanent opt-in; nothing enabled without it
- [ ] template_analytics poll (daily, batched ≤10 templates)
- [ ] Cost impact on Template detail and Reclassification Alerts; works without opt-in using webhook data when present
- [ ] Seam-1 tests
