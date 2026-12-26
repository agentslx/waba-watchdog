# 21 — Webhook mode onboarding and connection health

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A direct Cloud API user switches a connection to Webhook mode: sees their webhook URL and verify token, the product subscribes their app to the WABA, and a health view shows last event received, last poll and errors per WABA.

**Blocked by:** 20, 04

**Status:** ready-for-agent

- [ ] UI shows webhook URL + verify token with copy buttons and guide for Meta dashboard field subscriptions
- [ ] Subscribes app to WABA via Graph API when permitted; clear guidance otherwise
- [ ] Connection health per WABA (Data Mode, last event, last poll, last error)
- [ ] Seam-1 tests
