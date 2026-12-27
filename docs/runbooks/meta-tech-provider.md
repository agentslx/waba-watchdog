# Meta Tech Provider setup (human steps)

Tech Provider is the third Data Mode (ADR-0005, ticket 41): a user clicks "Connect with Meta", picks a WABA in Meta's **Embedded Signup** popup, and monitoring starts, without a system user token to create. It runs on **our own Meta app**. Everything is behind the feature flag `tech_provider` (default off) and needs the config below; without it the option is hidden in the app and `ingest` answers 503 `tech_provider_unavailable`.

Start early: business verification and App Review take weeks.

## How it fits together

1. The app loads the Facebook JS SDK (`connect.facebook.net`, only on the click) with `NEXT_PUBLIC_META_APP_ID` and calls `FB.login` with `config_id` = `NEXT_PUBLIC_META_CONFIG_ID`, `response_type: "code"`, `override_default_response_type: true`, `extras.sessionInfoVersion: "3"`.
2. Meta posts a session info message (`WA_EMBEDDED_SIGNUP`, event `FINISH`) with the WABA id and Phone Number id; `FB.login` returns an authorization code (single use, about 30 s).
3. The app sends `{code, waba_id, phone_number_id}` to `POST /connections/tech-provider` (`ingest`, owner only, flags `waba_connections` + `tech_provider`).
4. `ingest` exchanges the code: `GET /oauth/access_token?client_id=<metaAppId>&client_secret=<metaAppSecret>&code=...` -> a business integration system user token. It checks the token with `debug_token` (issued to our app, has `whatsapp_business_management`, covers the WABA from the session info), claims the WABA (one Workspace per WABA), discovers Phone Numbers and Templates, stores the token sealed (`infra-cipher`, AAD field `system_user_token`) and never returns it, not even the last 4 characters.
5. `ingest` subscribes our app to the WABA (`POST /{waba}/subscribed_apps` with the business token). Result per WABA in the connection health (`subscription`); the app offers a retry (`POST /connections/{id}/tech-provider/subscribe`).
6. Meta sends the webhooks of **every** Tech Provider WABA to one URL: `POST <apiUrl>/webhooks/meta/tech-provider`, signed with our App Secret (`X-Hub-Signature-256`). `ingest` checks the signature, splits the body by `entry[].id` (WABA id), routes each part to the connection holding that WABA's claim, and handles it like any other webhook (sanitize, dedupe, Observations, health). Entries of WABAs nobody connected are dropped (logged). Delivery is never flag-gated.

The product stays advisory only: we read and subscribe our own data feed. We never send messages, register phone numbers or change the customer's setup, even though Embedded Signup also grants `whatsapp_business_messaging`.

## 1. Business verification

1. Meta Business Suite -> **Business settings -> Security Centre -> Business verification**: verify the legal entity that runs WABA Watchdog (registration document, address, phone, a domain with the business name). Same entity as on the landing legal pages.
2. Wait for "Verified" (days to weeks). Nothing below goes live before this.

## 2. The product Meta app

1. https://developers.facebook.com/apps -> **Create app** -> type **Business**, linked to the verified business portfolio. One app for prod; a second one for dev is fine (dev can stay in development mode with test users).
2. Add the **WhatsApp** product.
3. **App settings -> Basic**: Privacy Policy URL, Terms URL (landing legal pages), app icon, category, contact email, App Domains (the app domain). Copy the **App ID** and the **App Secret**.
4. **Facebook Login for Business -> Settings**: add the app origin(s) to **Allowed domains for the JavaScript SDK** (e.g. `https://app.<domain>`, `https://waba-watchdog-dev-app.pages.dev`) and turn on **Login with the JavaScript SDK**.

## 3. Tech Provider and App Review

1. App Dashboard -> **WhatsApp -> Quickstart / Partner** flow: apply as **Tech Provider** (accept the WhatsApp Business Solution terms).
2. **App Review -> Permissions and features**: request advanced access for
   - `whatsapp_business_management` (read WABAs, Phone Numbers, Templates; subscribe our app),
   - `whatsapp_business_messaging` (Meta requires it for Embedded Signup; we never send messages: say so in the review notes),
   - `business_management` if Meta asks for it in the review.
   Screencast: sign in to the app, Settings -> Add a Meta App Connection -> Connect with Meta -> pick a WABA -> the connection with its health. Explain that the product only monitors (Templates, Quality Rating, spend estimates).
3. Switch the app to **Live** mode once approved.

## 4. Embedded Signup configuration

1. App Dashboard -> **Facebook Login for Business -> Configurations -> Create configuration**.
2. Login variation: **WhatsApp Embedded Signup**. Token: **System-user access token** (never expires). Assets: WhatsApp accounts. Permissions: `whatsapp_business_management`, `whatsapp_business_messaging`.
3. Copy the **Configuration ID**.

## 5. Webhook of the product app

1. Make a verify token: `openssl rand -hex 32` (keep it for step 6).
2. App Dashboard -> **WhatsApp -> Configuration -> Webhook -> Edit**: Callback URL `<apiUrl>/webhooks/meta/tech-provider` (the edge Worker, e.g. `https://api.<domain>/webhooks/meta/tech-provider`), Verify token = step 1, **Verify and save**. This works only after step 6 is deployed (the handshake checks the token).
3. **Webhook fields -> Manage**: subscribe `messages`, `template_category_update`, `phone_number_quality_update`, `message_template_quality_update` (same list as Webhook mode, `WEBHOOK_FIELDS` in the app).

## 6. Config keys (Pulumi)

| Key | Kind | Goes to |
|---|---|---|
| `metaAppId` | public | `ingest` env `META_APP_ID`; app build `NEXT_PUBLIC_META_APP_ID` (also adds the Facebook SDK hosts to the app CSP) |
| `metaConfigId` | public | app build `NEXT_PUBLIC_META_CONFIG_ID` |
| `metaAppSecret` | `--secret` | SSM `meta_app_secret` (`ingest`: code exchange, webhook signatures) |
| `metaWebhookVerifyToken` | `--secret` | SSM `meta_webhook_verify_token` (`ingest`: webhook handshake) |

```sh
cd deployment
pulumi config set metaAppId 1234567890123456 --stack dev
pulumi config set metaConfigId 9876543210987654 --stack dev
pulumi config set --secret metaAppSecret <App Secret> --stack dev
pulumi config set --secret metaWebhookVerifyToken <token from 5.1> --stack dev
make deploy STACK=dev && make deploy-pages STACK=dev
```

All four go together (`pulumi up` fails on a partial set). Unset = Tech Provider off. Rotate the App Secret in Meta, then set `metaAppSecret` and deploy (webhooks signed with the old secret fail until then: Meta retries).

Local: `META_APP_ID`, `META_APP_SECRET`, `META_WEBHOOK_VERIFY_TOKEN` in the `ingest` env (`make dev`), `NEXT_PUBLIC_META_APP_ID` / `NEXT_PUBLIC_META_CONFIG_ID` for `make fe-dev`. The Facebook SDK needs the page origin in the allowed domains (2.4); `localhost` works only for app admins/testers in development mode.

## 7. Turn it on

1. Admin portal -> **Flags** -> `tech_provider`: on for one Workspace first, then globally.
2. Test: connect a test WABA, check in Meta (`GET /{waba}/subscribed_apps`) that our app is listed, send a test message, see the health turn **Healthy**.

## Open points to confirm in the first live test

- Meta's error code for a wrong App Secret on `oauth/access_token` (we map OAuth error 190 to an operator error and `100` to `signup_code_invalid`; code `1` would be retried and end as `meta_unavailable`).
- `debug_token` on a business token with the token itself as access token (as in Polling mode); if Meta wants an app token here, use `app_id|app_secret`.
- Whether Meta lists the WABA in the token's `granular_scopes` (if not, we accept the session info WABA after a successful read with the token).
