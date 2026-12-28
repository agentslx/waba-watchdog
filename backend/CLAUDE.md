# Backend conventions

Rust Cargo workspace. Rules in root `CLAUDE.md` apply. Run everything from the repo root with `make`.

## Layout

```
shared/entities/          package `shared-entities`: entities used by several features (domain code)
shared/modules/<name>/    package `infra-<name>`: trait + impls (impls behind cargo features)
features/<domain>/        package `<domain>`: one crate, one binary = one Lambda
  src/main.rs             init observability, `Config::from_env`, `Infra::from_config`, `infra_runtime::App::new(..).run()`
  src/lib.rs              `pub struct Infra` + `pub fn app(Infra) -> Router` (billing: `-> Billing`): composition root
  src/config.rs           `Config::from_env` (plain env values) + `impl Infra { from_config }`
  src/presentation/       lambda_handler.rs (router + handlers), schemas.rs (request/response types)
  src/domain/             usecases/<usecase>.rs, entities/<entity>.rs, repositories.rs (traits)
  src/data/               repository_impl.rs, datasources/<x>_datasource.rs (db, cache, meta_api)
  tests/                  Seam-1 and Seam-2 tests
```

Feature wiring (one style for every feature):

- `Config` (`config.rs`): only parses env into plain values (`infra_db::DbConfig`, URLs, flags). No live handles, no secrets. Bad values fail here, at cold start.
- `Infra` (`lib.rs`): every live handle `app` needs (db, clock, bus, verifier, cipher, `infra_http::Client`, payments, ...) plus resolved settings (origins, URLs). `Infra::from_config(&config)` (in `config.rs`) builds it: connects, reads secrets, builds clients. Always hold a `SharedClock` and the shared HTTP client here, never build them in `data/`.
- `app(infra)` (`lib.rs`): wires `Infra` into repositories / state and returns the router. No env reads, no I/O.
- Tests build `Infra { .. }` directly with in-memory impls (`Db::memory()`, `MemoryBus`, `FakeClock`, `FakeTokenVerifier`, wiremock URLs) and call `app(infra)`.

Local ports (`PORT` overrides): ingest 8081, workspace 8082, billing 8083, admin 8084, auth 8085, spend 8086, templates 8087, alerts 8088. Next features take 8089, 8090, ...

CORS: only the edge Worker sets CORS headers (`edge/src/cors.ts`); Lambdas never add a CORS layer. Locally `infra_runtime::App::run` adds one dev-only layer when `DEV_CORS_ORIGINS` is set (comma separated exact origins; one invalid origin fails the start; refused with `APP_ENV=prod` and on Lambda). The `make dev*` targets set it to the app and admin dev origins, so the frontends can call the local servers directly (or go through `make edge-dev`).

Outbound HTTP (`infra-http`): one client config for everything, `infra_http::client(DEFAULT_TIMEOUT)` (rustls, our user agent, redirects off against SSRF). Build it once in `Infra::from_config` and clone it into datasources and module impls (Paddle, OIDC, notifiers, workspace API). A shorter limit for one call: `RequestBuilder::timeout`. Customer-chosen URLs (Action Webhook) use `infra_http::public_client(timeout)` instead: https only, no proxy, and a DNS resolver that refuses any name resolving to a non-public address (`is_public_ip`: loopback, private, link-local / cloud metadata, CGNAT, documentation, multicast, reserved; IPv4-mapped/NAT64/6to4 judged by the inner IPv4), checked at connect time (no DNS-rebinding gap). IP-literal hosts skip DNS, so check them with `is_public_ip` first.

## Meta Graph API (`infra-meta-graph`, product only)

Only in the composition root and `data/`. Domain code calls its own port (`ingest`: `MetaGraph`).

```rust
let graph = GraphClient::new(http.clone(), &config.meta_graph_url); // Infra::from_config; META_GRAPH_URL, default DEFAULT_BASE_URL
let info = graph.debug_token(token).await?;          // is_valid, scopes, waba_ids() (granular_scopes target_ids)
graph.waba(token, waba_id).await?;                    // id, name, currency, timezone_id
graph.phone_numbers(token, waba_id).await?;           // every page; also message_templates
graph.subscribe_app(token, waba_id).await?;           // POST /{waba}/subscribed_apps (the token's app), Webhook mode
graph.check_app_secret(app_id, app_secret).await?;    // `app_id|app_secret` as app token; wrong pair = InvalidToken
graph.exchange_code(app_id, app_secret, code).await?; // Embedded Signup code -> business token; bad code = InvalidCode
```

- Token in `Authorization: Bearer` (debug_token also needs it as `input_token`); errors never carry URLs. Never log tokens.
- Rate limits: throttled (codes 4, 17, 32, 613, 80004, 80008, 130429, HTTP 429) and transient (1, 2, `is_transient`, 5xx) answers are retried with backoff (`RetryPolicy`, default 3 tries, max 5 s sleep), honoring `Retry-After` and `X-Business-Use-Case-Usage` `estimated_time_to_regain_access`. A longer wait returns `Error::RateLimited { retry_after }` at once (HTTP routes answer 503 `meta_rate_limited` + `Retry-After`; pollers retry next run).
- Tests: `infra_meta_graph::fake::FakeMeta` (feature `fake`, wiremock): `add_token(FakeToken::read_only(&[waba]))`, `add_waba(FakeWaba::new(..).phone(..).template(..))`, `throttle_next`, `too_many_requests_next`, `fail_next`, `page_size`, `requests()`. Use `RetryPolicy::fast()`. Contract: `shared/modules/meta-graph/tests/client.rs`.
- Fake (Webhook mode): `add_app(id, secret)`, `FakeToken::for_app(id)` (`debug_token` `app_id`, default `DEFAULT_APP_ID`), `.cannot_subscribe()` (permission error 200), `subscribed_apps(waba)`; `requests()` lists non-GET calls as `POST <path>`.
- Webhook Data Mode (ticket 21, `ingest`, flag `webhook_mode` on top of `waba_connections`): `PUT /connections/{id}/webhook` `{app_id, app_secret}` checks the secret with Meta, seals it, stores a fresh verify token hashed (returned once, with `webhook.path`), then subscribes the token's app per WABA (status per WABA: `subscribed` | `not_permitted` | `token_from_other_app` (token's `app_id` differs: we never call) | `token_rejected` | `failed`). `POST .../webhook/subscribe` retries, `POST .../webhook/verify-token` rotates the token, `DELETE .../webhook` goes back to Polling (POSTs to the URL get 404). Webhook delivery is never flag-gated.
- Tech Provider Data Mode (ticket 41, `ingest`, flag `tech_provider` (default off) on top of `waba_connections`; runbook `docs/runbooks/meta-tech-provider.md`): the product's own Meta app = `Infra.tech_provider` (`ProductApp`; env `META_APP_ID` + secrets `meta_app_secret`, `meta_webhook_verify_token`; unset = 503 `tech_provider_unavailable`). `POST /connections/tech-provider` `{code, waba_id, phone_number_id?}` exchanges the code, checks the token (our app, read scope, covers the WABA), claims + discovers, stores the token sealed with `token_hint: None` (never returned), subscribes our app (status in health `subscription`, retry `POST .../tech-provider/subscribe`) -> 201 `{connection}`. Token rotation and Webhook mode refuse it (409 `tech_provider_connection`). App webhooks: `GET|POST /webhooks/meta/tech-provider` (our verify token / App Secret), split by `entry[].id` and routed via `waba_claim` to Tech Provider connections (`receive_app_webhook`), unknown WABAs dropped; never flag-gated. Fake: `meta.add_signup_code(code, app_id, token)`.
- Connection health (`domain/entities/connection_health.rs`, `assess`): table `connection_health`, one row per (connection, WABA or `connection`, kind `event|poll|issue|subscription`). Writers: webhook receive (event per `entry[].id`; `webhook_signature_invalid` / `webhook_processing_failed` connection-wide), connect + token rotation + Template poll (poll; a Meta error is an issue). Event and issue writes are memoized per instance (60 s). A poller in `ingest` records with `HealthRecorder::record(conn, &HealthScope::Waba(id), Signal::Poll {at} | Signal::Issue(..))` (issue codes `token_rejected`, `waba_not_accessible`, `meta_rate_limited`, `meta_unavailable`). State: `failing` while an issue is newer than the last success on its path (push issues only count in push Data Modes); push modes `awaiting_first_event` until an event; Polling `stale` after 2 days without a poll.
- Coverage Watermark + Safety Poll (ticket 24, `domain/entities/coverage_watermark.rs`, Seam 2 `tests/coverage_watermark.rs`): webhook receive writes the push mark per (WABA, kind) after publish+mark (`CoverageWatermarks::pushed`, best effort); every successful poll writes the poll mark. A poller asks `poll_needed(PollRun::Safety|Routine, mode, push_healthy(..), watermark, now)`: Safety always polls; Routine skips only a covered push-mode WABA. New pollers (27, 31) add a `DataKind` and reuse it.
- Quality Rating (ticket 27, `ingest` owns it; `docs/design.md` section 5): state on `waba_phone_number` (`quality_known`, `quality_revision`, `quality_checked_at`, `quality_changed_at`), rules `domain/entities/phone_quality.rs::assess` (Seam 2 `tests/phone_quality.rs`), use case `poll_quality.rs` (`observe_quality`: publish `phone_quality.changed` then save with a version check, `PhoneQualityStore` / `QualitySignals`). Schedule `poll-quality` hourly (04:00 UTC = Safety Poll), `DataKind::PhoneQuality`. `ingest::events` handles its own `observation.phone_quality_update` (no rating in Meta's payload) with `refresh_after_push`. Flag `quality_monitoring`. Seam 1 `tests/quality_monitoring.rs`; fake `FakeMeta::update_phone`.
- Meta App Connections live in `ingest` (product, all Data Modes; `workspace` stays generic for the template): `/connections` routes, global `waba_claim` (one Workspace per WABA, put-if-absent in the connect transaction), WABAs/Phone Numbers under their parent (Templates are not stored in `ingest`: the Template poll and connect publish `observation.template_state`, `templates` keeps the state, see `docs/design.md` section 5). The first WABA's currency goes to `workspace` as `workspace.currency_suggested` (applied only while the currency is the initial default). Flag `waba_connections` gates every `/connections` route (403 `feature_disabled` after auth, before any Meta call).

## Observability (`infra-observability`)

`let _observability = infra_observability::init();` first in `main` (keep the guard). JSON logs to stdout; with `SENTRY_DSN` set (Pulumi), `tracing::error!` and panics go to Sentry, `warn!`/`info!` become breadcrumbs. Errors only (no tracing, sessions, logs). Every event passes `scrub` (emails, tokens, phone numbers, query strings, cookies, bodies removed; user = id only), but still never log PII on purpose. Tags: `SENTRY_ENVIRONMENT` (default `APP_ENV`), `SENTRY_RELEASE`.

## Layer rule

`domain` (`src/domain/**` or `src/domain.rs`) must not name `infra_*`, `axum`, `lambda_*`, `tokio`, `tower*`, `hyper`, `reqwest`, `aws_*`, `std::{env,fs,net,io,process,thread}`, `SystemTime`/`Instant`/`UNIX_EPOCH`, another feature crate (any layer), or any `crate::` path other than `crate::domain` (allow-list; also through `super::`). `tracing`, `serde`, `thiserror`, `async-trait`, `shared_entities` are fine. `shared/entities/Cargo.toml` must not list `infra-*`, web or AWS crates in any dependency table (also not renamed with `package = "..."`). `scripts/check-layers.sh` checks both (part of `make lint`; it reads each file whole, so multi-line `use` groups count, and `//` comments are ignored); it works because every infra crate has the `infra-` prefix, so never name an infra crate otherwise. `check-layers.sh --self-test` (also in `make lint`) runs it on `scripts/check-layers-fixtures/`: each `bad-*` fixture must be rejected, `good-*` must pass; add a fixture when you extend a rule. Keep tests out of `src/domain/` (put them in `tests/`), since test code would need tokio.

Repository traits: `#[async_trait] pub trait XRepository: Send + Sync`, held in state as `Arc<dyn XRepository>`.

## Add a module

1. `shared/modules/<name>/` with package `infra-<name>`, `edition.workspace = true` etc.
2. Trait in `src/lib.rs`; each impl in its own file behind a cargo feature (e.g. `memory`, `dynamodb`).
3. Add it to `[workspace.dependencies]` in `backend/Cargo.toml`.
4. Contract suite (Seam 3) run against every impl.

## Declare and use a table (`infra-db`)

Only in `data/` (datasources). Domain code never sees `infra_db`.

```rust
use infra_db::{Db, Entity, Index, Key, Query, Transaction};

pub const BY_NAME: Index = Index::new("by_name");      // declared index (max 2, append-only)

impl Entity for TemplateRow {                           // a serde struct in data/
    const TABLE: &'static str = "template";             // [a-z0-9_], unique
    const INDEXES: &'static [Index] = &[BY_NAME];
    fn key(&self) -> Key { Key::new(&self.waba_id, &self.template_id) } // child under parent
    fn index_key(&self, i: &Index) -> Option<Key> {     // None = not in index (sparse)
        (*i == BY_NAME).then(|| Key::new(&self.name, &self.waba_id))
    }
    fn expires_at(&self) -> Option<i64> { None }        // Unix secs for TTL retention
}

let templates = db.table::<TemplateRow>();             // Table<T>, cheap to clone
templates.get(&key).await?;                            // Option<T>; get_versioned -> Versioned<T>
templates.query(Query::partition(waba).prefix("2026-").limit(50).after(cursor)).await?; // Page<T>
templates.query(Query::index(BY_NAME, name)).await?;
templates.put(&t).await?;                              // put_if_absent / put_if_version -> Error::ConditionFailed
templates.add(&seed, "micros", 1500).await?;           // atomic integer add, creates from seed
templates.delete(&key).await?;
db.transact(Transaction::new().put_if_absent(&a).add(&seed, "micros", 5)).await?; // <=100, all-or-nothing
```

- Composition root: `infra_db::DbConfig::from_env()?` in `Config`, `.connect().await?` in `Infra::from_config` (features `memory` + `dynamodb`): `DYNAMODB_ENDPOINT` = DynamoDB Local (table `DYNAMODB_TABLE`, default `waba-watchdog`), else `DYNAMODB_TABLE` = AWS, else in-memory (refused with `APP_ENV=prod` and on Lambda: `infra_env::deployed`, the one guard for every local shortcut). Tests: `Db::memory()`. Never read these env vars in a feature.
- Expired items (TTL) are gone for every read and condition, in both impls. "Now" comes from the `Db`'s clock (wall clock by default); a test with a `FakeClock` passes the same clock: `Db::memory().with_clock(clock.clone())`, so TTL follows the test's time.
- Contract suite: `shared/modules/db/tests/contract.rs`. Add a case there for any new behavior. DynamoDB run: `make db test-dynamodb` (skipped unless `DYNAMODB_ENDPOINT` is set; CI runs it).

## Secrets and credential encryption (`infra-secrets`, `infra-cipher`)

Only in the composition root and `data/`. Domain code sees plain values.

```rust
let secrets = infra_secrets::from_env().await;        // SSM if SSM_PREFIX is set (feature `ssm`), else env (refused when deployed)
let keys = secrets.get(infra_secrets::names::CIPHER_MASTER_KEYS).await?; // env CIPHER_MASTER_KEYS / SSM <prefix>/cipher_master_keys
let cipher: Arc<dyn Cipher> = Arc::new(Keyring::parse(&keys)?); // "2:<b64 32B>,1:<b64 32B>"; seals with highest version

let aad = Aad::new(&[workspace_id, connection_id, "app_secret"]); // bind to row + field
let sealed: Sealed = cipher.seal(secret.as_bytes(), &aad)?;  // store `Sealed` (key_version + base64) in the row
let plain = cipher.open(&sealed, &aad)?;                      // fails on wrong AAD/key/tampering
```

- Scheme: AES-256-GCM envelope (random data key per value, wrapped by the master key; details in `shared/modules/cipher/src/lib.rs`). Rotation: prepend a new version to the keyring; old values still open. Re-seal to retire a key.
- Tests: `Keyring::parse` with a fake key, `infra_secrets::MemorySecrets`. Local dev: `make` exports a fake `CIPHER_MASTER_KEYS`.
- Never log secrets, tokens, or `Sealed` values. Tokens are never returned to clients (last 4 chars only).

## Add a feature

1. Copy the `features/ingest` shape (Feature wiring above): package name = domain name = binary name (so `cargo lambda build --release --arm64 -p <domain>` makes its `bootstrap`).
2. Use only `[workspace.dependencies]` versions (`foo.workspace = true`). New external crates go there first.
3. Pick the next local port, add a row above.
4. Deploy: add one entry to `deployment/src/domains.ts` (env, secrets, publishes, subscribed event types, schedules, smoke request). See `deployment/README.md`.

## Auth (`infra-auth`)

User-facing routes take the extractor; the handler never parses tokens.

```rust
use infra_auth::{AdminUser, AuthUser, SharedVerifier};

#[derive(Clone)]
pub struct AppState { pub verifier: SharedVerifier, /* repos */ }
impl FromRef<AppState> for SharedVerifier { fn from_ref(s: &AppState) -> Self { s.verifier.clone() } }

async fn handler(State(s): State<AppState>, AuthUser(user): AuthUser) -> Response { .. } // user: shared_entities::User
async fn admin(AdminUser(user): AdminUser) -> Response { .. }                            // + 403 unless role admin + two-step verified
```

- No/invalid `Authorization: Bearer` -> 401 `{"code":"unauthorized"}` (key store down -> 503 `auth_unavailable`); `AdminUser` without the role -> 403 `{"code":"forbidden"}`; an admin whose token `amr` lacks `otp` -> 403 `mfa_enrollment_required` (no TOTP yet) / `mfa_required` (dev tokens bypass it). Seam-1 admin users: `User::new(..).with_amr(&["email", "otp"]).with_mfa_enrolled(true)`. Behind the edge Worker the token arrives in `X-Client-Authorization` (SigV4 takes `Authorization`); the extractor reads it first.
- `User { id, email (lowercased), email_verified, roles }` is identity only. The Profile (user record, Member, Workspace) comes from the `workspace` feature (`GET /workspace` provisions it).
- Reading another feature's tables: never redeclare its rows. The owner exposes a read model in its `data/` (e.g. `workspace::directory::Directory`: users by email prefix, Workspaces newest first, Members); the reader depends on the owner crate as a library and wraps it in its own repository impl (see `features/admin`).
- Exception, on purpose: `billing` finds the caller's Workspace over HTTP (`GET /workspace` with the caller's token, `data/datasources/workspace_api_datasource.rs`), not through the read model. Reason: that call also provisions the Profile on first use, so `GET /billing` works in any call order; a read model never writes, so with it a not-yet-provisioned user would need a new error path in billing and the app. Admin only reads users that already exist, so the read model fits there. Revisit if `billing` must work while `workspace` is down.
- Composition root: `infra_auth::from_env().await` (features `jwt`, `dev`): `AUTH_MODE=jwt` (default; `AUTH_ISSUER`, `AUTH_AUDIENCE`, secret `auth_verification_keys`; deployment: add `secrets: ["auth_verification_keys"]` and the two env vars) or `AUTH_MODE=dev` (local only, refused when `APP_ENV=prod` or on Lambda; `make dev-*` default, `DEV_AUTH_MODE=jwt` for real tokens). Runbook: `docs/runbooks/auth.md`.
- Tokens come from our `auth` feature (ADR-0009): EdDSA JWT, 15 min, claims `sub` (internal user id, a UUID: opaque, never parse it), `email`, `email_verified`, `role` (array), `amr` (`["email","otp"]`), `mfa_enrolled`, `sid`. `jwt::JwtVerifier` checks `alg`, `kid` (several keys during rotation), signature, `iss`, `aud`, `exp`/`iat` against the clock. Only `auth` holds the signing key.
- `auth` routes (`/auth/request-code`, `verify-code`, `refresh`, `logout`, `logout-all`; Google: `GET /auth/oidc/{provider}/{start,callback}`, providers from `AUTH_OIDC_PROVIDERS`, linking rules in `domain/usecases/oidc_login.rs`): see `features/auth/src/presentation/lambda_handler.rs`. Seam-1 fake OIDC provider: `features/auth/tests/common/oidc.rs` (wiremock + RS256 test key). Refresh token = HttpOnly cookie `waba_refresh` (`Path=/auth`), rotated on every use; reuse revokes the session, except a 30 s grace (access token only, max 3, only while the new token is unused; `docs/runbooks/auth.md`). Admin role: `make make-admin EMAIL=...` (stored on the `auth_user` record, in the token from the next refresh; a grace refresh keeps the session's `amr`). Two-Step Verification (TOTP, ticket 46): `domain/usecases/mfa.rs`, routes `/auth/mfa/*`, runbook section "Two-Step Verification (TOTP)".
- Seam-1 tests: `infra_auth::testing::FakeTokenVerifier::new().with("token", user)` (feature `testing`), send `Authorization: Bearer token`.
- Error bodies of user-facing APIs are `{"code": "<snake_case>"}`; the app translates the code (`errors.<code>`). Build them with `infra_runtime::http::error_response(status, code)` (and `json_body` for 400 `invalid_body`), never a local copy.
- Email codes are bound to the requesting browser (Login Attempt cookie `waba_login`) and a passed code sets the Known Device cookie `waba_device` (own request budget). All auth cookies come from one builder: `features/auth/src/presentation/cookies.rs`. Limits and trade-offs: runbook "Email code limits".

## Notifier and i18n

- `infra-i18n`: build `Catalog::embedded()` once at cold start; `catalog.render(Locale::from_tag(tag), "key", &Args::new().str("name", v))`. Keys live in `shared/modules/i18n/locales/<tag>.ftl`; `en.ftl` is the source. A new key goes into all 6 files in the same change, else `make test` fails (`tests/catalog_parity.rs`). Never-translated terms stay as is.
- `infra-notifier`: render text first (i18n), then `notifier.send(&Destination, &Notification)`. Hold one `Arc<dyn Notifier>` (a `Dispatcher` with one route per `ChannelKind`) in state; give every impl the shared `Infra.http` client (`infra_http::client`). Slack and Discord post only to their own webhook addresses (`infra_notifier::check_webhook_url`: https, `hooks.slack.com/services/`, `discord.com/api/webhooks/`; SSRF guard): call it before saving a Channel too; tests against wiremock use `.with_unchecked_urls()` (ignored when deployed). Notification fields are plain text, never markup. Retry only `DeliveryError::Retryable` (respect `retry_after`); `Permanent` marks the delivery failed.
- Action Webhook (feature `action_webhook`, `ActionWebhook::new(public_client)`): `Destination::ActionWebhook {url, body, headers}` (the feature builds and signs the JSON; the `Notification` is unused). `check_webhook_url(ChannelKind::ActionWebhook, url)`: https, no user info, port 443 or >= 1024, a dotted non-local host name (`localhost`, `.local`, `.internal`, ...) or a public IP literal, <= 2048 chars. Body <= 64 KiB, answer read up to 4 KiB, 2xx = delivered, 3xx/4xx permanent, 408/429/5xx/network retryable.
- Seam-1 tests use `RecordingNotifier` (feature `memory`) and assert on `sent()`.

## Alerts (`alerts`, ticket 23)

- Signals in over SNS (`reclassification.detected` v1 so far; a new Alert type = an `AlertKind` variant + `AlertFacts` + Playbook variant + catalog keys). `usecases::raise_alert`: one Alert per signal id (marker `alert_signal`, 7 d), at most one active Alert per `dedupe_key` (type + Template, row `alert_active`); a signal about the same fact joins it (`repeats`), another fact or an Applied Reclassification supersedes the active one (resolved, `superseded_by`). First-read signals (`first_seen`) are shown, not delivered.
- Quality Alerts (ticket 27): `phone_quality.changed` v1 -> `raise_quality` via `alert::quality_decision` (Seam 2 `tests/quality_alert.rs`): type `quality_downgrade`, key per Phone Number; same rating joins, a further drop supersedes keeping the start rating (`from_rating`), a recovery to it (GREEN if unknown) resolves with `Resolution::Recovered` (`recovered_to`), partial recovery is ignored. Playbook variants `quality_yellow` / `quality_red` (editable like the others; extra placeholder `{phone}`), sent per thresholds `quality_min_rating` + `quality_notify_first_seen` (`threshold::quality_delivers`), deep link `DeepLink::PhoneNumber` (`/settings/#phone-<id>`). API: `template`/`to_category` null for quality Alerts; `phone_number`, `from_quality`, `to_quality`, `resolved.recovered_to`.
- Outbox: the Alert, its marker, active key and one `alert_delivery` row per routed Channel are one transaction; then one attempt inline, retries by schedule `deliver-alerts` (5 min, sparse index `due_deliveries`). Attempt = claim (`next_attempt_at = now + 120 s` with `put_if_version`), resolve the Channel now, render, send. Backoff 1 m, 5 m, 30 m, 2 h, 6 h (Retry-After honored, capped), 6 attempts, then `failed` + health counter `delivery_failed`. At-least-once: a crash mid-send sends again after the lease.
- Channels (ticket 25, `domain/entities/channel.rs`, `usecases/manage_channels.rs`, routes `/alerts/channels*` in `presentation/channels_handler.rs`, flag `alert_channels`): the implicit `owner-email` Channel (owner address + language from `workspace::directory`; only routing and language change, never removed) + up to 19 added ones: Slack / Discord (pasted incoming webhook URL, `check_webhook_url` before saving, sealed with `infra-cipher` AAD `[ws, channel, "webhook_url"]`, returned masked `host/…last4`), Telegram (chat linked through the product bot, below), email (one recipient each). `Channel.alert_types`: `None` = every type (also later ones), a list (empty = paused); `route()` filters on it. Language = Channel override > recipient language > `en`. Flag off: owner email only. `WorkspaceChannels` (`data/channels_impl.rs`) is the `ChannelDirectory`; a removed Channel's pending Delivery is `skipped`. Added Channels get footer `channel-footer` (the owner keeps `alert-email-footer`). 'Send test' (`POST .../{id}/test`): one message now, 30 s cooldown per Channel, result `{status, retryable, reason}`. Seam 1 with fake channel servers: `tests/channels_api.rs` (`common::seam1::channels_app()`: wiremock as Slack, Discord, Telegram Bot API; `unchecked_webhook_urls`, ignored when deployed).
- Action Webhook (ticket 26, `domain/entities/action_webhook.rs`, flag `action_webhook` on top of `alert_channels`, default on): kind `action_webhook`, any public HTTPS URL (`check_webhook_url`), sealed like webhook URLs; its signing secret (`whsec_` + 64 hex, `RandomSecrets`, port `SecretGenerator`) is sealed with AAD `[ws, channel, "signing_secret"]`, returned only in the create answer and by `POST /alerts/channels/{id}/signing-secret` (rotation, old secret invalid at once), kept when the URL changes. `NotifierSender` builds `action_webhook::payload` (schema v1: `schema_version`, `event` `alert.opened`|`test`, `id` (Alert id, stable across retries), `sent_at`, `advisory: true`, `notice`, `locale`, `workspace_id`, `suggested_action {action: pause|review|none, target: template|phone_number, reason}` (`suggest`; `quality_downgrade` -> `review` on `phone_number`, reason `quality_dropped_to_red|yellow`), `scope {waba_id, template_id, template_name, template_language, phone_number_id, display_phone_number}` (fields that don't apply are null), `alert`, `facts` (per `alert.type`: Reclassification `from_category`...; quality `from_quality`, `to_quality`, `detected_at`, `first_seen`), `playbook`; quality fields joined v1 unbumped, v1 was unpublished) from `OutgoingMessage.event` and signs every attempt: `X-Watchdog-Timestamp` + `X-Watchdog-Signature: v1=<hex HMAC-SHA256(secret, "<ts>.<body>")>` (+ `X-Watchdog-Event`, `X-Watchdog-Delivery`); `verify` is the receiver reference (300 s replay window). A new Alert type adds an arm in `suggest`, `scope` and `facts`, and a line in the guide. Flag off: no new Action Webhooks / rotation (403 `feature_disabled`), existing ones get no Deliveries. Customer guide: app page `/alerts/channels/action-webhook`. Seam 2 `tests/action_webhook.rs`, Seam 1 `tests/action_webhook_api.rs` (wiremock receiver, signature verified).
- Telegram linking (`entities/telegram_link.rs`): `POST /alerts/channels/telegram/links` -> one-time code (30 min, global row `alert_telegram_link`) + `t.me/<bot>?start=<code>` / `?startgroup=<code>`; `GET .../links/{code}` reads the bot's `getUpdates` (offset row `alert_telegram_offset`), stores the chat of `/start[@bot] <code>`, then confirms; creating the Channel with `telegram_link` uses the code up. Bot: `TELEGRAM_BOT_USERNAME` + secret `telegram_bot_token` (Pulumi `telegramBotUsername`, `telegramBotToken`); unset = `telegram.available: false`, 503 `telegram_unavailable`. The bot must have no webhook.
- Texts: `alert-*` / `playbook-*` keys (backend catalog); the API renders title, summary and Playbook in `?locale=`, emails in the recipient's language; deep links `<APP_URL>/<locale>/...` (Template detail, Lint, Appeal Pack of the revision for Applied to Marketing). Local: no `SES_FROM_ADDRESS` = emails logged (`make dev-alerts`).
- Alert Thresholds (ticket 40, `domain/entities/threshold.rs`, Seam 2 `tests/thresholds.rs`): `REGISTRY` of typed entries (`ThresholdDef {key, rule, kind: Bool | Int{min,max,unit} | Choice{options}}`); effective value (`resolve`) = Workspace override > admin default > code default, a stored value that no longer fits is ignored. Read once when an Alert opens (`raise_alert`: `threshold::delivers` decides if it is sent; the app always shows it). Today: `reclassification_min_severity` (info), `reclassification_notify_first_seen` (false), `quality_min_rating` (`yellow` = every drop is sent, `red` = only drops to RED), `quality_notify_first_seen` (false). A new rule (27, 32, 33) adds its entries + an arm in `delivers` (or reads `Thresholds::int(..)` in its own rule) + catalog strings in app (`alertThresholds.items.<key>`) and admin; nothing else. Routes: app `GET /alerts/settings`, `PUT /alerts/settings/thresholds/{key}` (owner); admin `GET|PUT /alerts/admin/thresholds[/{key}]` (reason required, audited `alerts.threshold.set|cleared`). Tables `alert_threshold_default` (one `global` partition), `alert_threshold_override` (per Workspace).
- Playbook editor (ticket 40, `entities/playbook_content.rs`, `usecases/playbook.rs`): operator texts per variant, locale (6) and field (`what`, `why`, step), plain text with `{template}` `{from}` `{to}` `{waba}` `{deadline}` `{phone}` (quality), <= 1000 chars. Every save = a new immutable version (`alert_playbook_version`, `put_if_absent` on the number = optimistic lock, audited `alerts.playbook.saved`); an Alert keeps `playbook_version` from its creation and renders with `playbook_of` (unset field / locale = built-in Fluent text). Routes `/alerts/admin/playbooks[/{variant}[/preview]]`, Seam 1 `tests/settings_api.rs`.
- `tools/*`: dev-only binaries (not Lambdas), e.g. `make notify-test CHANNEL=telegram LOCALE=vi`.

## Event bus and Observations (`infra-event-bus`, ADR-0003)

Only in the composition root and `data/`. Domain code publishes through its own port trait (e.g. `ObservationPublisher`) and sees shared schema types, never `Envelope`.

```rust
// publish (data/): one Envelope per event; body = JSON, filter attributes = event_type, event_version, workspace_id, connection_id
let e = Envelope::new(event_types::MESSAGE_STATUS, observation::VERSION, occurred_at, &status)?
    .with_id(stable_id).workspace(ws).connection(conn);  // stable id lets consumers drop redeliveries
bus.publish(&e).await?;                                  // Error::{TooLarge (>256 KiB), Backend, Serde}

// subscribe (another feature's main.rs): SNS -> Lambda; HTTP keeps working on the same Lambda
struct OnObservation { .. }
#[async_trait] impl EventHandler for OnObservation {
    async fn handle(&self, e: Envelope) -> Result<(), HandlerError> {   // idempotent; Err = SNS retry, then DLQ
        match e.event_type.as_str() {
            event_types::MESSAGE_STATUS if e.version == observation::VERSION => { let s: MessageStatus = e.decode()?; .. }
            _ => {}                                                      // ignore unknown types/versions
        }
        Ok(())
    }
}
infra_runtime::App::new("spend", app(infra)).on_events(Arc::new(OnObservation { .. })).run().await
```

- Delivery is at-least-once: publish first, write your dedupe marker only after the publish succeeded (never mark-then-publish: a crash in between loses the event). Always set a stable `with_id`; consumers dedupe by event id. Tests: `MemoryBus::fail_next(n)` (outage) and `stall_next(n)` (publish never returns; drop the request future with a timeout to simulate a crash).
- Composition root: `MemoryBus::new()` (tests, local) or `infra_event_bus::sns::SnsBus::from_env(topic_arn).await` (feature `sns`, env `EVENT_BUS_TOPIC_ARN`). In-process wiring: `memory_bus.subscribe(Filter::event_types([..]), handler)`.
- SNS subscription filter policy (Pulumi): `{"event_type": ["observation.message_status", ...]}` on message attributes.
- Event schemas live in `shared-entities` (`shared_entities::observation`: `Observation`, `MessageStatus`, `TemplateCategoryUpdate` + `Reclassification::{Impending, Applied}`, `PhoneQualityUpdate`, `TemplateQualityUpdate`, `TemplateState`, `event_types::*`, `VERSION`; `shared_entities::reclassification`: `ReclassificationDetected`, published by `templates`; `shared_entities::phone_quality`: `PhoneQualityChanged`, `QualityRating`, published by `ingest`). Never depend on another feature crate for its events. A breaking payload change bumps the version for that type.
- No end-user phone number leaves `ingest`: `sanitize_webhook` drops senders and turns `recipient_id` into `recipient_country` + `recipient_hash` (Recipient Hash, keyed per Workspace with secret `phone_hash_key`; `docs/runbooks/phone-hash-key.md`). Count per recipient by comparing `recipient_hash` values; never try to recover numbers.
- Tests: Seam 1 asserts on `MemoryBus::published()` / `published_of(type)` and `envelope.decode::<T>()`. Lambda dispatch: `infra_runtime::testing::{invoke_lambda, sns_event}`. Contract suite: `shared/modules/event-bus/tests/contract.rs` (memory + SNS against a wiremock endpoint).

## Clock and schedules (`infra-clock`, `infra_runtime::on_schedule`)

Never read `SystemTime` in handlers or use cases. Hold a `SharedClock` in state; domain use cases take `now: i64` (Unix seconds).

```rust
// Infra::from_config (every feature's Infra has `clock`)
clock: Arc::new(infra_clock::SystemClock),            // tests: infra_clock::FakeClock::at(T0) (feature `fake`), keep a clone
let now = state.clock.now();                           // in presentation, pass `now` into the use case
fake.advance(14 * infra_clock::DAY); fake.set(t);      // Seam 1: move time, then fire the schedule

// scheduled jobs: one Lambda, any number of named jobs
struct Jobs { .. }
#[async_trait] impl ScheduleHandler for Jobs {
    async fn handle(&self, e: ScheduleEvent) -> Result<(), HandlerError> {  // idempotent; Err = retry
        match e.name.as_str() { "end-expired-trials" => { .. } _ => {} }
        Ok(())
    }
}
infra_runtime::App::new("billing", router).on_events(..).on_schedule(Arc::new(Jobs { .. })).run().await
```

- Lambda payloads: EventBridge Scheduler with target input `{"schedule": "<job>"}` (preferred, Pulumi), or an EventBridge rule `Scheduled Event` (job = rule name). HTTP and SNS keep working on the same Lambda.
- Locally nothing fires on a schedule; write jobs so reads stay correct without them (e.g. trial expiry is computed from the clock on read; the job only records and announces it).
- Tests: `infra_runtime::testing::{invoke_lambda, schedule_event}`; contract: `shared/modules/runtime/tests/schedule_events.rs`.

## Plans and Entitlements (`billing`)

- Other domains never depend on the `billing` crate. Schemas: `shared_entities::entitlements` (`PlanId`, `Limit`, `Limits`, `Feature`, `Entitlements`, `EntitlementsChanged`, `event_types::ENTITLEMENTS_CHANGED`).
- Keep a local copy from `entitlements.changed` (full snapshot, already includes admin overrides; keep the latest `changed_at`, which only moves forward). No copy yet: treat as Free. There is no internal read API.
- Exceeding an Entitlement never blocks monitoring or Alerts: expose "over limit" only.
- Usage counts live in `billing` tables (`UsageGaugesRow`, `MonthlyUsageRow`); the domain owning a fact reports it (by event, added with that ticket). AI Lints: `templates` publishes `lint.ai_usage` (+1 counted, -1 failed review, stable event id; `shared_entities::lint`), billing adds it once per event id.

## LLM (Rig, ADR-0007)

- `rig-core` pinned exactly (`=0.42.0`: newer needs a newer toolchain than our 1.91.1), used directly in `data/` (see `features/templates/src/data/datasources/llm_datasource.rs`): `openai::Client::builder().api_key(..).base_url(..).http_client(infra_http client).build()?.completions_api()` = any OpenAI-compatible Chat Completions API. Domain code sees only its own port and pure prompt/parse functions. Long runs are async jobs (an own SNS event consumed by the same Lambda, polled by the app). Never log keys, prompts or model answers. Seam 1: wiremock as the provider (`features/templates/tests/lint_ai_api.rs`).
- Appeal Pack (ticket 37, `templates`): the AI appeal text reuses the same port and model (`ReviewPrompt.schema` = the answer's JSON Schema), job `appeal_pack.draft_requested`, counted against `llm_lints_per_month` like AI Lint. Seam 1 `tests/appeal_pack_api.rs`.
- The Plan catalog in `billing::domain::entities::plan` must equal `frontend/shared/plans` (`tests/catalog.rs` reads `frontend/shared/plans/catalog.json`, Agency WABA tiers included).
- Payments (`infra-payments`, features `memory`, `paddle`): only `billing` uses it, through its `PaymentGateway` port. Paddle is the source of truth for Subscriptions; `billing` keeps the newest snapshot by provider event time (out-of-order safe) and dedupes webhooks by event id (marked after the event was applied and published). A Subscription binds to a Workspace only with the HMAC `workspace_token` from checkout `custom_data` (`data/checkout_binding.rs`, secret `checkout_binding_key`) or when that Workspace already holds it. Setup, env and secrets: `docs/runbooks/paddle-setup.md`. Seam 1 replays `features/billing/tests/fixtures/paddle_webhooks/*.json` signed with the fake secret (`signature_header`).
- Regional Bands (ticket 34, `domain/entities/regional_band.rs`, `usecases/price_band.rs`): `ingest` publishes `regional_band.countries` (`shared_entities::regional_band::BandCountries`: sorted country codes + count of numbers without a known country, full snapshot after connect/remove, best effort) and billing keeps the newest `as_of` (`billing_band_countries`). Band = smallest discount among the monitored numbers; unknown, unlisted or none = A. Billing alone decides it (`GET /billing` `price_band`; checkout and Plan change charge its Paddle prices, keys `<line>_<cycle>_<b|c>`), refuses a cycle the band does not sell (422 `cycle_not_offered`: monthly under $15), and falls back to A for a band whose prices are incomplete (`sold_bands`, cold start). A band change never re-prices a running Subscription; the next Plan change uses the band then. Seam 2 `tests/regional_band.rs`, Seam 1 `tests/regional_pricing.rs`; amounts checked against `@waba/plans` in `tests/catalog.rs`.
- Discount Codes (ticket 11): admin routes in `billing` (`presentation/discount_admin_handler.rs`, `AdminUser`) write to Paddle first, then a local copy (`billing_discount`, display only) with the audit entry in one transaction. Checkout asks Paddle for a typed code (`find_discount`) and refuses it with 422 `discount_code_invalid|expired|used_up|not_applicable`. Founding-member offer: one Paddle discount (set up from the admin portal), applied by id to annual checkouts while `claimed < 100` (or the Workspace already holds a seat); a webhook Subscription carrying it claims a seat with one conditional transaction (`put_if_absent` member row + `put_if_version` counter, only while `claimed < 100`), so retries never count twice and the counter never passes 100 (Paddle's `usage_limit` is not a hard cap: runbook). Seam 1 with the fake: `common::app_with_fake_payments()` (`MemoryPayments`: `discounts`, `redeem_discount`, `signed_webhook`).

## Feature flags, health counters, audit log (`infra-flags`, `infra-health`, `infra-audit`)

Each module owns its table (tables API); nobody else declares it. Hold them in the composition root / `data/` / `presentation/`; domain code reads through its own port.

```rust
let flags = infra_flags::Flags::new(db.clone(), flag_catalog::CATALOG); // once per Lambda (in `Infra`); cached 30 s (`with_ttl`)
if flags.enabled(flag_catalog::LINT_RULES, Some(workspace_id)).await { .. } // effective value, see below
flags.all(Some(workspace_id)).await;                              // every catalog flag + effective value

let health = infra_health::HealthCounters::new(db.clone(), clock.clone());
health.incr(infra_health::counters::DEAD_LETTER, 1).await;        // best effort, never fails the caller
health.incr("ingest.poll_error", 1).await;                         // or `<domain>.<what>`, [a-z0-9_.]

let audit = infra_audit::AuditLog::new(db.clone());                // operator changes: who, when, before/after, reason
db.transact(audit.stage(Transaction::new().put_if_version(&row, &v), &entry)).await?; // atomic with the change
```

- Well-known counters: `delivery_failed`, `dead_letter`, `job_error`, `poll_error`, `event_error` (`counters::ALL`). Count per UTC day; rows expire after 90 days. Shown on admin `/health`.
- Flag catalog: mechanism `shared_entities::flags` (`FlagDef {name, default, scope: Global|Workspace, client_visible, costly}`, `effective`, `on_read_error`, `check_catalog`; generic); the product list is `shared_entities::flag_catalog::CATALOG` (product only, one file). Effective value = Workspace override > global override > catalog default; a `Global` flag ignores Workspace values; a name not in the catalog is off.
- Read error: the catalog default, but a `costly` flag (LLM or other paid calls) is off. `check_catalog` (test in `shared/entities/tests/flags.rs`) refuses a costly flag that defaults on, so neither a missing value nor a storage error ever starts spending.
- **Rule:** every new user-facing product feature gets a `CATALOG` entry (admin tools do not) and is gated after auth, before any Entitlement is counted (refuse with 403 `feature_disabled`, or a clear `disabled` state for an optional part). Every LLM-backed feature is `costly: true` and defaults off. Description string: `flags.catalog.<name>` in `messages/admin/{en,vi}.json`.
- Flags are toggled in the admin portal (`PUT /admin/flags/{name}`, 400 `unknown_flag` outside the catalog, `invalid_flag` for a Workspace value of a `Global` flag); `GET /admin/flags` lists every catalog flag with default, scope, effective value and overrides. The app reads `GET /workspace/features` (`{features: {name: bool}}`, `client_visible` flags only, `Cache-Control: private, max-age=30`). Names `[a-z][a-z0-9_.-]{0,63}`.
- Plan/Entitlement overrides belong to `billing` (it owns Entitlements): `GET /billing/admin/workspaces/{id}`, `POST .../overrides` (`AdminUser`). Billing applies them on top of the Plan, publishes `entitlements.changed` (reason `override_changed` / `override_expired`) and audits in the same transaction. Schedule `end-expired-overrides` (hourly) removes expired ones; reads already ignore them.

## Rate Card and pricing (`spend`, ticket 28)

Product-only (ADR-0008): lives in `spend`, never in the generic `admin`. Spec rules in `domain/usecases/price_message.rs`.

```rust
let book = spend::load_rate_cards(&infra).await?;             // RateCardBook: every version (one partition query)
let price = price_message(&book, &MessageToPrice {
    at, recipient_country: status.recipient_country.as_deref(),  // ISO alpha-2 from ingest
    category: pricing.category.as_deref(),                       // Meta's string, any spelling
    service_sent_before,                                         // Service msgs of this Phone Number earlier in service_month(at)
});
match price { Price::Priced(p) => p.amount.micros, Price::Free { .. } => 0, Price::Unpriced(reason) => .. }
```

- Version effective at `at` (00:00 UTC of its date; same date: upload beats repo, later upload wins). Country -> Market by that version's map (`*` = every other country). Empty cell, unknown country/category/Market -> `Unpriced`, never guessed. Service: first 1,000 per Phone Number per UTC calendar month free, then the Utility rate. Billability (first `delivered`/`read`, free entry points) is the caller's job.
- Versions: CSVs in `features/spend/rate_cards/<date>.csv` (format: `domain/entities/rate_card.rs`), listed in `data/builtin_rate_cards.rs`, seeded at cold start (`seed_rate_cards`, idempotent). Operators upload in the admin portal (`/spend/admin/rate-cards`, audited `spend.rate_card.uploaded`).

## Tests

- Seam 1: `features/<domain>/tests/*.rs` build the router with `<domain>::app(Infra { db: Db::memory(), .. })` (in-memory infra, see Feature wiring) and call `infra_runtime::testing::{get, send}` (dev-dependency `infra-runtime` with `features = ["testing"]`). Assert on status and body, and on stored state read back through the tables API (the feature's `pub` row types), never on key layouts.
- Meta webhook fixtures: `features/ingest/tests/fixtures/meta_webhooks/*.json`. They are signed in tests with the fake App Secret. Replay them to a server with `backend/scripts/replay-webhooks.sh`.
- Seam 2: dense domain logic, test-first, in `tests/`, calling `domain::usecases` directly.
- Shared fakes (in-memory db, bus, fake clock) live in their module crate behind a feature, not in features.
