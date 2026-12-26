# 05 — Notifier and backend i18n modules

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The backend can send a localized message to Slack, Discord, Telegram and email. A developer command sends a test notification in any launch locale.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] `notifier` module: Slack incoming webhook, Discord webhook, Telegram bot, email via SES; each behind the same trait; fake HTTP server in tests
- [ ] `i18n` module with Fluent catalogs for en, es-419, pt-BR, id, zh-CN, vi; missing key falls back to en and is reported in CI
- [ ] Dev command sends a localized test notification to a chosen channel
- [ ] Delivery errors returned as typed results (retryable vs permanent)
