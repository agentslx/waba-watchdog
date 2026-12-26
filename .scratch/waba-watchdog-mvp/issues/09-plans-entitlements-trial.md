# 09 — Plans, Entitlements and 14-day Pro trial

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Every new Workspace starts a 14-day Pro trial without a card and falls back to Free; the app shows the current Plan, trial days left and Entitlement usage. Exceeding an Entitlement only shows an upgrade prompt, never stops anything.

**Blocked by:** 07

**Status:** ready-for-agent

- [ ] `billing` Lambda with Plan catalog (Free, Starter, Pro, Agency; Scale/Enterprise as contact-only) and Entitlements per Plan per spec
- [ ] `payments` module trait (Paddle impl comes in 10)
- [ ] Trial starts at Workspace creation; scheduled job ends it and moves to Free
- [ ] Entitlement read API used by other domains; publishes Entitlement-changed events
- [ ] App: plan badge, trial banner, usage vs limits, upgrade prompts (all locales)
- [ ] Seam-1 tests incl. trial expiry with fake clock
