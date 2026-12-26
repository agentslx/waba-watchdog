# 03 — Webhook POST per Meta App Connection with signature check and payload dedupe

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A developer can seed a Meta App Connection locally, point a real Meta app (via cloudflared tunnel) or the fixture replay script at its webhook URL, and see signed payloads accepted, stored once, and bad signatures rejected. This is the early webhook validation milestone.

**Blocked by:** 02

**Status:** done

- [x] `secrets` module (SSM impl + local/env impl) and `cipher` module (AES-256-GCM envelope, AAD = workspace id + connection id, key_version)
- [x] Dev seed command creates a Meta App Connection with encrypted app secret/token and a hashed verify token
- [x] Webhook URL is per connection; GET verify uses that connection's verify token
- [x] POST verifies `X-Hub-Signature-256` over the raw body with the connection's App Secret before parsing; mismatch → 401, nothing stored
- [x] Whole-payload dedupe by sha256(body) with conditional put; duplicates return 200 and are not reprocessed
- [x] Raw payload stored with 30-day TTL; dedupe keys 7-day TTL
- [x] Fixture replay script signs real-shaped Meta payloads and sends them to local or tunnel URL
- [x] Runbook: tunnel setup + Meta dashboard "Test" button walkthrough

## Comments

**Done (agent).** New crates `infra-secrets`, `infra-cipher`; `ingest` now serves `GET|POST /webhooks/meta/{connection_id}`. The ticket-01 `/webhook` route, `ConfiguredVerifyTokenRepository` and `META_WEBHOOK_VERIFY_TOKEN` are removed. Tests: cipher contract 13, secrets contract 3, ingest Seam 1: 6 GET + 13 POST.

Decisions later tickets must know:
- **Composition root:** `ingest::app(Infra { db, cipher })`. `Infra::from_config(&Config)` picks the db (`DYNAMODB_ENDPOINT` -> DynamoDB Local, `DYNAMODB_TABLE` -> AWS, else memory). The keyring comes from secret `cipher_master_keys` via `infra_secrets::from_env()`: SSM `<SSM_PREFIX>/cipher_master_keys` when `SSM_PREFIX` is set, else env `CIPHER_MASTER_KEYS`. Pulumi (ticket 16) must create that SecureString and set `SSM_PREFIX` + `DYNAMODB_TABLE`.
- **Cipher scheme:** AES-256-GCM envelope. Per value: a random 256-bit data key encrypts the plaintext (random nonce, AAD). The current master key wraps the data key (random nonce, AAD + key_version, so relabelling the version fails). `Sealed { key_version: u32, ciphertext: base64(wrap_nonce|wrapped_key|nonce|ct+tag) }`. Keyring string `"2:<b64>,1:<b64>"`: seals with the highest version, opens any held version. AAD = length-prefixed `[workspace_id, connection_id, field]` with field `app_secret` or `system_user_token`. Adding the field name is stricter than the design's `workspace|connection`: a sealed value cannot be swapped between fields.
- **Connection table** `meta_app_connection` (row `ingest::data::datasources::db_datasource::MetaAppConnectionRow`): key `Key::single(connection_id)` (direct lookup), index `by_workspace` = (workspace_id, connection_id). Fields: `connection_id`, `workspace_id`, `app_id`, `app_secret: Sealed`, `system_user_token: Option<Sealed>`, `verify_token_sha256` (hex; compare in constant time), `created_at` (Unix secs). Ids are v4 UUIDs. Verify tokens are 64 hex chars (2x UUIDv4 = 244 random bits) and shown once.
- **Webhook storage:** `webhook_dedupe` key (connection_id, sha256 hex of the body), TTL 7d. `webhook_payload` key (connection_id, `{received_at:012}#{sha256}`), raw UTF-8 body, TTL 30d. Both are written in one transaction (put_if_absent dedupe + put payload). A duplicate gets 200 and is not stored. Dedupe is per connection.
- **POST statuses:** unknown connection 404. Missing, malformed or wrong signature 401 (nothing stored). Valid signature but non-UTF-8 body 400. Store error 500 (Meta retries). Otherwise 200. The body is never parsed in this ticket.
- **Ticket 04 hook point:** `domain::usecases::receive_webhook` returns `StoreOutcome::{Stored, Duplicate}`. Parse and publish Observations only on `Stored`.
- **Fixtures:** `backend/features/ingest/tests/fixtures/meta_webhooks/*.json` (8 files: statuses sent/delivered+read with PMP pricing, failed 131049, category impending/applied/applied-without-previous, phone quality, template quality). Template ids above 2^53 are JSON numbers, as Meta sends them. Test App Secret: `fake-app-secret-for-tests` (`tests/common/mod.rs`).
- **Dev tools:** `make seed` (bin `seed-connection`, needs a persistent db). `META_APP_SECRET=... make dev` seeds the in-memory server at startup (local only, never on Lambda). `make replay URL=...` runs `backend/scripts/replay-webhooks.sh` (openssl + curl; `REPEAT`, `BAD_SIGNATURE`). Runbook: `docs/runbooks/webhook-local-testing.md`.
- **Deps** (rustc 1.91): `aws-sdk-ssm 1.106.0`, `aes-gcm 0.10.3`, `hmac 0.12.1`, `sha2 0.10.9`, `subtle 2.6.1`, `hex 0.4.3`, `base64 0.22.1`.

Open:
- The `seed-connection` + DynamoDB Local path was not run locally (Docker daemon not running). The in-memory path was checked end to end: server seed, GET verify, replay of all fixtures x2 -> 200, bad signature -> 401.
- The SSM impl is not covered by an automated test (needs AWS). It is a small wrapper with a cache.
- Fixture shapes follow Meta docs, not captured traffic. Replace them with real captured payloads (with ids scrubbed) after the first live test. `phone_number_quality_update` may carry extra fields in newer API versions.
- Connections belong to the `workspace` domain per design. The row lives in `ingest` for now. When `workspace` lands (ticket 21), move `MetaAppConnectionRow` to a shared data crate or have `workspace` own writes, and keep the table shape.
- `cargo lambda build -p ingest` now also builds the `seed-connection` bin (harmless; deploy only `ingest`).
