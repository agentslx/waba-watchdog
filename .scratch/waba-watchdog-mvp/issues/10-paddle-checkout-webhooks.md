# 10 — Paddle checkout, webhooks and customer portal

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A user picks Starter, Pro or Agency (monthly or annual) on the app's pricing page, pays in Paddle checkout, and their Entitlements update. Upgrades, downgrades, cancellations and payment failures from Paddle webhooks are reflected; the user can open Paddle's customer portal.

**Blocked by:** 09

**Status:** ready-for-agent

- [ ] Paddle impl of `payments` module (sandbox for dev)
- [ ] Paddle webhook endpoint verifies Paddle signature, dedupes events, maps subscription states to Plan + Entitlements
- [ ] Agency extra-WABA pricing (+$9, $6 from 51st) as quantity
- [ ] App pricing page with monthly/annual toggle, highlighted Pro, prices from shared Plan catalog
- [ ] Customer portal link
- [ ] Seam-1 tests with recorded Paddle webhook fixtures (duplicate, out-of-order events)
