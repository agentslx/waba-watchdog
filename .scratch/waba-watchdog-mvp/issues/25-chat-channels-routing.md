# 25 — Chat Channels, routing and delivery retries

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users add Slack, Discord and Telegram Channels, choose which Alert types go where and the language per Channel; failed deliveries are retried and shown as failed if they keep failing.

**Blocked by:** 23

**Status:** ready-for-agent

- [ ] Channel CRUD with a 'send test' button
- [ ] Routing rules per Alert type
- [ ] Per-Channel locale override
- [ ] Outbox retries with backoff; permanent failure visible on the Alert and in admin health
- [ ] Seam-1 tests with fake channel servers
