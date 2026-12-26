# 26 — Action Webhook (advisory)

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users add an Action Webhook Channel; Alerts POST an HMAC-signed payload with a suggested action (e.g. pause) and scope to their automation, clearly labelled advisory only. Ready-made n8n and Make recipes are documented.

**Blocked by:** 25

**Status:** ready-for-agent

- [ ] Signing secret generated per Channel; signature header documented
- [ ] Payload schema versioned; includes suggested_action and scope (WABA, Template)
- [ ] UI and docs state advisory only
- [ ] n8n and Make recipe guides (all locales)
- [ ] Seam-1 test verifies signature
