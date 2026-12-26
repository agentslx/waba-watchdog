# 28 — Rate Card and pricing engine

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The product can price any message: recipient country → Market → Rate Card price for the version effective at the message time, with the free Service tier and 'unpriced' for unknowns. The operator uploads new Rate Card versions in admin.

**Blocked by:** 19

**Status:** ready-for-agent

- [ ] Versioned Rate Card CSV in repo loaded at deploy; admin upload with effective date and version history
- [ ] Country from recipient phone number; country → Market map
- [ ] Service: 1,000 free per calendar month per Phone Number, then Utility rate
- [ ] Unknown country/category → unpriced, never guessed
- [ ] Seam-2 tests (test-first) covering all rules
