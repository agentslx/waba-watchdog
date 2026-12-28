# 25 — Chat Channels, routing and delivery retries

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users add Slack, Discord and Telegram Channels, choose which Alert types go where and the language per Channel; failed deliveries are retried and shown as failed if they keep failing.

**Blocked by:** 23

**Status:** done

- [x] Channel CRUD with a 'send test' button
- [x] Routing rules per Alert type
- [x] Per-Channel locale override
- [x] Outbox retries with backoff; permanent failure visible on the Alert and in admin health
- [x] Seam-1 tests with fake channel servers

## Comments

- Done (agent). Channels live in `alerts` (`/alerts/channels*`, flag `alert_channels`, basic, default on). App page `/alerts/channels`, linked from the Alerts page (no nav item).
- Kinds: owner email (implicit, routing + language only), Slack / Discord (pasted incoming webhook URL; host allow-list `hooks.slack.com/services/`, `discord.com|discordapp.com/api/webhooks/`, https, via `infra_notifier::check_webhook_url`; sealed with `infra-cipher`, returned masked), Telegram (one product bot; chat linked with a one-time `/start <code>` deep link, read over `getUpdates`), email recipients (one Channel per address). Max 20 per Workspace.
- Routing: per Channel, every Alert type (also later ones) or a chosen list (empty = paused). Language: per-Channel override (6 locales) > recipient language > `en`.
- Retries: unchanged outbox (1 m..6 h, 6 attempts); failure shows per Channel on the Alert (name, last error) + health `delivery_failed`. A removed Channel's pending Delivery is skipped.
- Config: Pulumi `telegramBotUsername` + secret `telegramBotToken` (SSM `telegram_bot_token`); `alerts` now also reads `cipher_master_keys`. Runbook items 19-20 updated.
- Deviations: added email recipients are not verified by a confirmation email (test send has a 30 s cooldown per Channel); Telegram linking needs the bot without a webhook.
