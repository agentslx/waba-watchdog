# 41 — Tech Provider mode

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Behind a feature flag, a user connects through Meta's one-click signup as a Tech Provider and the WABA joins the same monitoring as other Data Modes.

**Blocked by:** 20, 12

**Status:** done

- [x] Embedded signup flow and token exchange
- [x] Data Mode = Tech Provider feeds the same Observations
- [x] Feature flag off by default; documented Meta prerequisites (business verification, App Review)
- [x] Seam-1 tests with fake Meta

## Comments

**Done (agent).** Flow: the app (flag `tech_provider` `=== true` and `NEXT_PUBLIC_META_APP_ID` + `NEXT_PUBLIC_META_CONFIG_ID` set) shows "Connect with Meta" on top of the connect form; the Facebook JS SDK loads on click, `FB.login` with `config_id`, `response_type: code`; the `WA_EMBEDDED_SIGNUP` session info message (facebook.com origins only) gives WABA id + Phone Number id. `POST /connections/tech-provider` `{code, waba_id, phone_number_id?}` (`ingest`, owner, flags `waba_connections` + `tech_provider`) -> code exchange (`GET /oauth/access_token`, product App ID + App Secret, `infra_meta_graph::GraphClient::exchange_code`), `debug_token` check (our app, read scope, covers the WABA), claim + discovery, token sealed and never returned (`token_last4: null`), our app subscribed (`subscribed_apps`; status in health, retry `POST /connections/{id}/tech-provider/subscribe`) -> 201 `{connection}`.

- Errors: 422 `signup_code_invalid`, 409 `tech_provider_connection` (token rotation / Webhook mode on a Tech Provider connection), 503 `tech_provider_unavailable` (product app not configured or Meta refuses our App Secret), plus the Polling ones (`waba_not_accessible`, `token_invalid`, `waba_already_connected`, ...).
- Webhooks of the product app: one URL `GET|POST /webhooks/meta/tech-provider` (our verify token / App Secret). Body split by `entry[].id`, routed via `waba_claim` to the Tech Provider connection, each part through the same store path (sanitize, dedupe, Observations, health `event`). Unknown WABAs dropped. Not flag-gated. Edge already routes `/webhooks/meta/`.
- Health: `DataMode::receives_push()` reused; `subscription` now also shown for Tech Provider.
- Config: Pulumi `metaAppId`, `metaConfigId` (public), secrets `metaAppSecret` (SSM `meta_app_secret`), `metaWebhookVerifyToken` (SSM `meta_webhook_verify_token`); all four together. Env `META_APP_ID`. Runbook `docs/runbooks/meta-tech-provider.md`; `third-party-setup.md` row 17 updated.
- CSP: Facebook SDK hosts in the app only when `NEXT_PUBLIC_META_APP_ID` is set.
- Tests: meta-graph contract +2; ingest Seam 1 `tech_provider.rs` 14, Seam 2 `tech_provider_payload.rs` 6, config +1; app Vitest `tech-provider-connect.test.tsx` 4, `embedded-signup.test.ts` 3, config +1; e2e `tech-provider.spec.ts` (6 locales + 2); deploy tests +2; CSP test +1.

Open / human:
- Meta business verification, Tech Provider application, App Review, Embedded Signup configuration, app webhook: runbook.
- Confirm live: error code for a wrong App Secret on the code exchange, whether `debug_token` works with the business token itself, and whether the WABA shows in `granular_scopes`.
- Removing a Tech Provider connection does not unsubscribe our app on Meta's side (its webhooks are dropped as unrouted).

