# 23 — First Alert end to end: Reclassification by email with Playbook

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** When a Reclassification is detected, an Alert opens, is emailed to the owner in their language, and appears on the Alerts page with its Playbook (what happened, why it matters, next steps with deep links); the user can acknowledge and resolve it.

**Blocked by:** 22, 05

**Status:** ready-for-agent

- [ ] `alerts` Lambda consumes signals, creates Alerts (open/acknowledged/resolved), dedupes repeated signals
- [ ] Outbox-based delivery to email Channel
- [ ] Alerts page with filters and history; Playbook per Alert type with deep links to Template detail
- [ ] Texts localized via backend i18n
- [ ] Seam-1 tests: signal in → Alert stored + email sent via fake
