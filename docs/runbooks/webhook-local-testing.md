# Runbook: test Meta webhooks locally

Goal: a real Meta app (or the fixture replay script) sends signed webhooks to the local `ingest` server, which accepts them, stores each payload once and rejects bad signatures.

Route: `GET|POST /webhooks/meta/{connection_id}`, one per Meta App Connection.

## 0. Needs

- Rust toolchain (see `README.md`), `openssl`, `curl`.
- `cloudflared` for a public HTTPS URL: `brew install cloudflared`. No account needed for quick tunnels.
- A Meta app with the WhatsApp product (only for steps 3-4). The App Secret is in App Dashboard > App settings > Basic > App secret.
- Optional: Docker for DynamoDB Local (data survives restarts).

## 1. Start a tunnel

```sh
cloudflared tunnel --url http://localhost:8081
```

It prints `https://<random-words>.trycloudflare.com`. Keep it running. The URL changes on every start, so you must update the Meta dashboard each time.

## 2. Start ingest and seed a Meta App Connection

The seed prints the callback URL and the plain verify token **once**. Only the SHA-256 hash of the token is stored, and the App Secret is stored encrypted.

**Without Docker (in-memory db, data lost when it stops):**

```sh
META_APP_SECRET=<app secret> PUBLIC_BASE_URL=https://<random-words>.trycloudflare.com make dev
```

**With DynamoDB Local (data survives restarts):**

```sh
make db
META_APP_SECRET=<app secret> PUBLIC_BASE_URL=https://<random-words>.trycloudflare.com make seed
DYNAMODB_ENDPOINT=http://localhost:8000 make dev
```

Optional env for the seed: `META_APP_ID`, `META_SYSTEM_USER_TOKEN`, `SEED_WORKSPACE_ID` (default `ws-dev`).

Output:

```
Meta App Connection created (workspace ws-dev)
  connection id: 1983250f-...
  callback URL:  https://<random-words>.trycloudflare.com/webhooks/meta/1983250f-...
  verify token:  09ee1e2d...  (shown once, stored hashed)
```

Check it locally:

```sh
curl '<callback URL>?hub.mode=subscribe&hub.verify_token=<verify token>&hub.challenge=42'   # -> 42
```

## 3. Configure the Meta app dashboard

1. App Dashboard > WhatsApp > Configuration > Webhook > Edit.
2. Callback URL = the printed callback URL (the tunnel one). Verify token = the printed verify token.
3. Click "Verify and save". Meta calls `GET` on the URL. The server log shows `200`. A `403` means wrong token, and a `404` means the connection id is unknown (for example, the in-memory server was restarted, so you need to seed again).
4. Webhook fields: subscribe to `messages`, `template_category_update`, `phone_number_quality_update` and `message_template_quality_update`.

To receive real events for a WABA, that WABA must also subscribe to the app (`POST /{WABA_ID}/subscribed_apps` with a token that can manage the WABA). The "Test" button does not need this.

### Through the app (ticket 21) instead of the seed

Connect the WABA in Polling mode first (Settings > Meta App Connections, a system user token created in the same Meta app), then "Set up Webhook mode" and enter App ID + App Secret. The backend checks the secret with Meta (`GET /{app_id}` with `app_id|app_secret`), returns the callback URL and the verify token once, and calls `subscribed_apps` for every WABA. The card shows the result per WABA (`subscribed`, `not_permitted`, `token_from_other_app`, `token_rejected`, `failed`) and the connection health (last event, last poll, last error). Locally the callback URL is `NEXT_PUBLIC_INGEST_API_URL` + `/webhooks/meta/<id>`: replace the origin with the tunnel URL in the Meta dashboard. A `401` from a wrong App Secret shows up as `webhook_signature_invalid` on the card.

## 4. Use the dashboard "Test" button

In the App Dashboard, go to Webhooks (or WhatsApp > Configuration > Webhook fields). For a field (e.g. `template_category_update`), click "Test". Meta POSTs a sample payload that is signed with the App Secret.

- Server log `200`: the signature is valid and the payload is stored (or it was a duplicate, which is also `200`).
- `401`: the App Secret used in the seed does not match the app. Seed again with the right secret.

Never log or paste the App Secret or the verify token into tickets or chat.

## 5. Replay signed fixtures

Fixtures are real-shaped Meta payloads in `backend/features/ingest/tests/fixtures/meta_webhooks/`:

- message statuses with PMP pricing (`sent`, `delivered` + `read`), and a `failed` status with frequency cap error 131049
- `template_category_update`: impending (`correct_category`), applied (`previous_category`), and applied without `previous_category`
- `phone_number_quality_update`, `message_template_quality_update`

They use fake ids. The template ids are above 2^53 and must stay strings.

```sh
META_APP_SECRET=<same secret as the seed> make replay URL=<callback URL>
# or choose files and options:
META_APP_SECRET=... REPEAT=2 backend/scripts/replay-webhooks.sh <callback URL> <fixture.json>...
META_APP_SECRET=... BAD_SIGNATURE=1 backend/scripts/replay-webhooks.sh <callback URL>   # expect 401
```

The script signs the exact file bytes (`X-Hub-Signature-256: sha256=<HMAC-SHA256 hex>`) and prints the status per file. It exits non-zero if any status is not 200. With `REPEAT=2`, the second send of each fixture is a duplicate: it gets `200` and is not stored again.

## Troubleshooting

- `401` on every POST: the secret differs between the seed and the replay or Meta app. Also check that a proxy in front of the server does not change the body (the signature covers the raw bytes).
- `404`: the connection id in the URL is not in this db.
- `cipher_master_keys` not found: run through `make` (it exports a fake local `CIPHER_MASTER_KEYS`), or export it yourself.
- `phone_hash_key` not found: same, `make` exports a fake `PHONE_HASH_KEY` (`docs/runbooks/phone-hash-key.md`). Stored payloads and Observations carry `recipient_country` + `recipient_hash`, never the recipient's number.
