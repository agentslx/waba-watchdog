# 20 — Connect a WABA in Polling mode

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** In the onboarding wizard a user (BSP or direct) is guided to create a read-only system user token, adds a Meta App Connection, and sees their WABAs, Phone Numbers and Templates discovered automatically.

**Blocked by:** 19

**Status:** ready-for-agent

- [ ] Wizard picks Data Mode from simple questions (BSP or not) and shows step-by-step guidance in all locales
- [ ] `meta-graph` module: Graph API client with rate-limit handling; fake Meta server in tests
- [ ] Token validated against the WABA before saving; encrypted storage; only last 4 chars ever returned
- [ ] A WABA already connected to another Workspace is rejected
- [ ] Discovery of WABAs, Phone Numbers, Templates; WABA currency read for default Workspace Currency
- [ ] Rotate and remove connection
- [ ] Seam-1 tests with fake Meta server
