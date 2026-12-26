# 05 — Notifier and backend i18n modules

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The backend can send a localized message to Slack, Discord, Telegram and email. A developer command sends a test notification in any launch locale.

**Blocked by:** 01

**Status:** done

- [x] `notifier` module: Slack incoming webhook, Discord webhook, Telegram bot, email via SES; each behind the same trait; fake HTTP server in tests
- [x] `i18n` module with Fluent catalogs for en, es-419, pt-BR, id, zh-CN, vi; missing key falls back to en and is reported in CI
- [x] Dev command sends a localized test notification to a chosen channel
- [x] Delivery errors returned as typed results (retryable vs permanent)

## Comments

Built: `infra-notifier` (`backend/shared/modules/notifier`), `infra-i18n` (`backend/shared/modules/i18n`), dev command `notify-test` (`backend/tools/notify-test`, `make notify-test CHANNEL=slack|discord|telegram|email LOCALE=vi`). New workspace member glob `tools/*` (dev-only binaries, not Lambdas).

Notifier API:
- `Notifier::send(&Destination, &Notification) -> Result<(), DeliveryError>`. `Notification { title, body, severity, links: Vec<Link> }` is plain localized text; impls escape/format (Slack attachment+blocks with `&<>` escaped mrkdwn and URL buttons, Discord embed with markdown escaped and `allowed_mentions` empty, Telegram `parse_mode=HTML`, SES subject + text + simple HTML).
- `Destination::{Slack{webhook_url}, Discord{webhook_url}, Telegram{chat_id}, Email{to}}`; URLs are `Secret` (Debug redacted). Telegram bot token is config of `TelegramBot`.
- `DeliveryError::{Retryable{reason, retry_after}, Permanent{reason}}`: 408/429/5xx/timeout/network -> retryable (Retry-After header, Telegram `parameters.retry_after`); other 4xx -> permanent. Reasons never carry URLs/tokens.
- Features: `slack`, `discord`, `telegram`, `ses`, `memory` (`RecordingNotifier` fake with `fail_next`). `Dispatcher::new().route(ChannelKind::X, Arc<dyn Notifier>)` routes by destination kind; one shared client: `http_client(DEFAULT_TIMEOUT)` (reqwest, rustls). `SesEmail::new(client, from)` / `SesEmail::from_env(from)`.
- Tests: wiremock for Slack/Discord/Telegram + one HTTP status contract over all three; SES = real SDK client pointed at wiremock (retries off).

i18n API: `Catalog::embedded()?`, `catalog.render(Locale, key, &Args::new().str(..).num(..)) -> String`; `Locale::from_tag("pt-br")` (exact, then language, else `en`). Missing key -> `en` (warn log) -> key itself (error log). `catalog.key_mismatches()` lists missing/extra keys per locale; `tests/catalog_parity.rs` fails `make test` on any mismatch.

Add a key: add it to `locales/en.ftl`, then the same key to all 5 other `.ftl` files in the same change (professional translation; never translate WABA Watchdog, WABA, Meta, WhatsApp, BSP, Category names, Slack/Discord/Telegram). Add a locale: add a `Locale` variant (+ `ALL`, `tag`, `from_tag`, `source`) and `locales/<tag>.ftl` with every key.

Notes: AWS SDK pinned to the last versions that build on Rust 1.91 (`aws-sdk-sesv2` 1.114, `aws-config` 1.8.14); newer need 1.94. Real-service sends not tried (no credentials here). The Action Webhook Channel is not in this module (ticket 26).
