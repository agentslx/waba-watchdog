# 21 — Webhook mode onboarding and connection health

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A direct Cloud API user switches a connection to Webhook mode: sees their webhook URL and verify token, the product subscribes their app to the WABA, and a health view shows last event received, last poll and errors per WABA.

**Blocked by:** 20, 04

**Status:** done

- [x] UI shows webhook URL + verify token with copy buttons and guide for Meta dashboard field subscriptions
- [x] Subscribes app to WABA via Graph API when permitted; clear guidance otherwise
- [x] Connection health per WABA (Data Mode, last event, last poll, last error)
- [x] Seam-1 tests

## Comments

**Done (agent).** Flow: connect in Polling (ticket 20), then switch the connection to Webhook mode. The system user token stays (Safety Poll, `subscribed_apps`).

- API (`ingest`, owner only, flags `waba_connections` + `webhook_mode`): `PUT /connections/{id}/webhook` `{app_id, app_secret}` -> 200 `{connection, verify_token}`; `POST .../webhook/subscribe` (retry) and `DELETE .../webhook` (back to Polling) -> `{connection}`; `POST .../webhook/verify-token` -> `{connection, verify_token}`. New errors: 422 `app_id_invalid` | `app_secret_invalid`, 409 `webhook_not_enabled`. Webhook delivery (`/webhooks/meta/{id}`) is not flag-gated: turning the flag off must not drop data.
- Every connection now has `webhook {path, app_id, configured_at} | null`; every WABA `health {state, last_event_at, last_poll_at, last_error {code, at}, subscription {status, at}}`. The callback URL is built in the app from the ingest API origin + `path` (the edge Worker already routes `/webhooks/meta/`), so no new backend config.
- App Secret checked with Meta before saving (`GET /{app_id}` with `app_id|app_secret`), sealed with AAD field `app_secret`; verify token: fresh 64 hex, hashed, shown once (a new one can be made any time).
- Subscription: if the token's `debug_token` `app_id` differs from the given App ID we do not call Meta (`token_from_other_app`); else `POST /{waba}/subscribed_apps`; permission error -> `not_permitted` (guidance: give the system user full control, or call `subscribed_apps` yourself), bad token -> `token_rejected`, busy -> `failed`. Stored per WABA as a health signal.
- Health: table `connection_health` (row per connection + scope + kind). Domain rules in `domain/entities/connection_health.rs` (`assess`, Seam 2 `tests/connection_health.rs`). Webhook event writes and issue writes are memoized per Lambda instance for 60 s (bounded writes under load or bad-signature floods).
- Data Mode stays extensible for ticket 41: `DataMode::receives_push()` decides which signals count; Tech Provider gets the same health rules as Webhook.
- Tests: meta-graph contract +3; ingest Seam 2 health 10, Seam 1 `webhook_mode.rs` 13; app Vitest `webhook-setup.test.tsx` 6; e2e Webhook mode per locale (6).

Open / for later tickets:
- "Last poll" today comes from discovery at connect and from token rotation. Scheduled pollers (22, 27, 31) should record `Signal::Poll` / `Signal::Issue` per WABA through `HealthRecorder` (ingest) so Polling connections do not show `stale` after 2 days. A poller outside `ingest` needs an event or an ingest API for that (not built).
- Meta behaviour to confirm in a live test: error code for a wrong App Secret on `GET /{app_id}` (we treat 190/not found as invalid), and that `subscribed_apps` works with a `whatsapp_business_management`-only system user token.
