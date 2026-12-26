# 30 — Workspace Currency and daily FX

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** All money is shown in the Workspace Currency (default the WABA's Meta currency, user can change it), converted with daily ECB rates only when currencies differ.

**Blocked by:** 29

**Status:** ready-for-agent

- [ ] Daily FX job (frankfurter.app) stores rates
- [ ] Amounts kept in original currency; conversion at read time
- [ ] Currency setting UI; locale-aware number formatting
- [ ] Seam-1 tests with fixed rates
