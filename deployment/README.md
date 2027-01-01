# deployment

Pulumi (TypeScript) program for the backend: one DynamoDB table, one Lambda per domain with an `AWS_IAM` Function URL, the SNS event bus with filtered subscriptions + DLQs, EventBridge Scheduler (group + role), SSM SecureString secrets, 14-day log groups and the $1 AWS Budgets alarm; plus the Cloudflare edge Worker (`edge/`) with its IAM invoker user, three Cloudflare Pages projects (app, admin, landing) and Cloudflare Access in front of the admin portal and the admin API paths. Stacks: `dev`, `prod` (one AWS account). Design: `docs/design.md` section 2, ADRs 0001-0004.

Nothing here has a fixed monthly cost: no customer-managed KMS key, no NAT, no API Gateway, no Secrets Manager. SQS queues are only dead-letter targets (no Lambda pollers), so they make no requests while idle.

## Layout

| Path | What |
|---|---|
| `src/domains.ts` | **Domain list.** One entry = one Lambda: name, env, table access, publishes, secrets, subscribed event types, schedules, smoke request. |
| `src/backend.ts` | All resources, built from the domain list. |
| `src/edge.ts` | Edge Worker: IAM invoker user + key, Cloudflare Worker script + bindings, workers.dev, optional custom domain. Route table from `routes` in the domain list. |
| `src/pages.ts` | Pages projects (direct upload, no Cloudflare builds), Access apps + policy (email one-time PIN, `adminEmails`) on the admin project and on the admin API paths of the edge (`access` routes; the Worker verifies the JWT, `edge/README.md`), public build env per site. |
| `scripts/deploy-pages.ts` | Builds app/admin/landing with the stack's build env and runs `wrangler pages deploy` (`make deploy-pages`). |
| `src/edge-bundle.ts` | Worker bundle path (`edge/dist/index.js`, `EDGE_BUNDLE` overrides) and settings read from `edge/wrangler.jsonc`. |
| `src/artifacts.ts` | Artifact path: `deployment/dist/<domain>/bootstrap.zip` (`LAMBDA_ARTIFACTS_DIR` overrides). |
| `index.ts` | Reads stack config, checks artifacts exist, calls `createBackend`, `createPages`, `createEdge`; output `pages` feeds the upload script. |
| `scripts/build-lambdas.ts` | `cargo lambda build --release --arm64 -p <d> --bin <d> --output-format zip` per domain. |
| `scripts/smoke.ts` | SigV4-signed request to each Function URL. |
| `test/*.test.ts` | Pulumi mock tests (`make deploy-test`, also in CI): backend, edge, pages + Access. |
| `Pulumi.<stack>.yaml` | Stack config (secrets encrypted with the stack passphrase). |

## Add a domain

Add one entry to `domains` in `src/domains.ts`, e.g.

```ts
{
  name: "billing",                                   // crate = binary = domain
  secrets: ["cipher_master_keys"],                   // SSM_PREFIX + ssm:GetParameter on these only
  publishes: true,                                   // EVENT_BUS_TOPIC_ARN + sns:Publish
  subscribes: ["observation.message_status"],        // SNS filter policy on `event_type` + DLQ
  schedules: [{ name: "trial-expiry", expression: "rate(1 hour)" }],
  env: (ctx) => ({ PADDLE_ENV: ctx.appEnv === "prod" ? "production" : "sandbox" }),
  routes: [{ prefix: "/billing" }],                  // public via the edge Worker (omit = internal only)
  smoke: { method: "GET", path: "/billing/plans", expectStatus: 200 },
}
```

Every Lambda gets `APP_ENV`, `RUST_LOG=info` and (unless `table: "none"`) `DYNAMODB_TABLE`. A new secret name goes into `secrets` in the same file (value from a Pulumi config secret). Schedules invoke the Lambda with `{"schedule": "<name>", ...input}`; `infra-runtime` dispatches them to the domain's `ScheduleHandler` (`App::on_schedule`; billing: trial/override expiry, ingest: Template polling `poll-templates` daily + `poll-templates-month-end`; spend: daily FX `update-fx`; alerts: delivery retries `deliver-alerts` every 5 minutes).

## Deploy order

`make deploy STACK=dev` (or `STACK=prod`, same command) does everything in this order:

1. **Backend** (`pulumi up`): table, SNS, SSM, Lambdas + Function URLs, Scheduler.
2. **Edge Worker** (same `pulumi up`, needs the Function URLs): script, bindings, workers.dev.
3. **Pages projects** (same `pulumi up`, before the Worker in the program because the Worker's CORS list takes their origins).
4. **Access** (same `pulumi up`): the admin project is protected before any admin content is uploaded.
5. **Pages content** (`make deploy-pages`, run by `make deploy`): builds app (`frontend/app/out`), admin (`frontend/admin/dist`), landing (`frontend/landing/dist`) with the public env from the stack output `pages` and uploads each with `wrangler pages deploy --branch main`. Only the frontends changed: `make deploy-pages STACK=dev [ONLY=app,admin]`.

Why direct upload and not Pages Git builds: no GitHub connection to manage, the build env comes from Pulumi (one source of truth), the pnpm workspace builds the same way as CI, and it does not use the free plan's 500 builds/month. Pages and Access are free (Access free plan: up to 50 users).

The API URL the Lambdas (billing -> workspace) and the frontends use is the edge Worker: `https://<edgeHostname>`, else `https://waba-watchdog-<stack>-edge.<cloudflareWorkersSubdomain>.workers.dev` (or `apiUrl` to override). It is computed from config, not from the Worker resource, so there is no dependency cycle.

## Prerequisites

- Node >= 22.23 and pnpm (`make deploy-install`).
- Pulumi CLI (`brew install pulumi`).
- Rust toolchain + `cargo-lambda` (`brew install cargo-lambda/tap/cargo-lambda`), plus a cross-compiler for arm64 Linux, one of:
  - `brew install zig` (default `cargo lambda` compiler), or
  - Docker running and `CARGO_LAMBDA_FLAGS='--compiler cross'` (env for `make deploy-build` / `make deploy`).
- For Cloudflare (edge, Pages, Access): `make edge-install fe-install` (wrangler and the frontend deps) and `CLOUDFLARE_API_TOKEN` with Account: Workers Scripts Edit, Cloudflare Pages Edit, Access: Apps and Policies Edit, Access: Organizations, Identity Providers, and Groups Edit (+ Zone DNS / Workers Routes Edit for custom domains). Cloudflare Zero Trust must be activated once in the dashboard (free plan, pick a team name).
- AWS credentials for the target account in the shell (`aws login` / `AWS_PROFILE`). The deployer needs rights for IAM, Lambda, DynamoDB, SNS, SQS, Scheduler, SSM, CloudWatch Logs, Budgets.

## State and passphrase

State is local: `deployment/.pulumi-state/` (git-ignored, synced by Dropbox). The Makefile sets `PULUMI_BACKEND_URL=file://<repo>/deployment/.pulumi-state`, so you do not need `pulumi login` (which would change the global backend for other projects). Running `pulumi` by hand: `export PULUMI_BACKEND_URL=file://$PWD/.pulumi-state` from `deployment/`.

**Never run two `pulumi up` at the same time** (another machine, another worktree): Dropbox sync is not a lock. Deploy from the main checkout only; a git worktree has its own empty `.pulumi-state/`.

Secrets provider: `passphrase` (not `awskms`, which would need a $1/month KMS key). One passphrase per stack, kept outside the repo in a password manager and in a file:

```sh
mkdir -p ~/.config/waba-watchdog && chmod 700 ~/.config/waba-watchdog
openssl rand -base64 32 > ~/.config/waba-watchdog/pulumi-dev.passphrase
chmod 600 ~/.config/waba-watchdog/pulumi-dev.passphrase
```

The Makefile uses `~/.config/waba-watchdog/pulumi-$(STACK).passphrase` unless `PULUMI_CONFIG_PASSPHRASE` or `PULUMI_CONFIG_PASSPHRASE_FILE` is set. Losing the passphrase means losing the encrypted config values and state secrets (the cipher keyring is also in SSM, back it up).

## First deploy (dev)

```sh
make deploy-install
make deploy-init STACK=dev            # adds encryptionsalt to Pulumi.dev.yaml (commit it)
cd deployment
export PULUMI_BACKEND_URL=file://$PWD/.pulumi-state
export PULUMI_CONFIG_PASSPHRASE_FILE=~/.config/waba-watchdog/pulumi-dev.passphrase
pulumi config set authIssuer https://api-dev.<domain> -s dev          # or the workers.dev URL
pulumi config set sesFromAddress 'WABA Watchdog <login@<domain>>' -s dev
make auth-keygen    # then set authSigningKey / authVerificationKeys / authCodeKey (docs/runbooks/auth.md)
pulumi config set budgetEmail <you@your-domain> -s dev
pulumi config set --secret cipherMasterKeys "1:$(openssl rand -base64 32)" -s dev
pulumi config set --secret phoneHashKey "1:$(openssl rand -base64 32)" -s dev
pulumi config set --secret checkoutBindingKey "$(openssl rand -hex 32)" -s dev
# Paddle sandbox (docs/runbooks/paddle-setup.md):
pulumi config set paddlePriceIds 'starter_monthly=pri_...,...' -s dev
pulumi config set --secret paddleApiKey pdl_sdbx_apikey_... -s dev
pulumi config set --secret paddleWebhookSecret pdl_ntfset_... -s dev
pulumi config set paddleClientToken test_... -s dev
# Cloudflare (edge + Pages + Access):
pulumi config set cloudflareAccountId <account id> -s dev
pulumi config set cloudflareWorkersSubdomain <name from <name>.workers.dev> -s dev
pulumi config set adminEmails you@example.com -s dev
# Optional: Sentry DSNs (sentryDsnBackend/App/Admin/Landing), analytics ids, *BuildEnv (see Pulumi.dev.yaml)
cd ..
make deploy STACK=dev                 # builds all Lambdas, then `pulumi up` (asks to confirm)
make smoke STACK=dev
```

Config keys (see `Pulumi.dev.yaml` / `Pulumi.prod.yaml`):

| Key | Required | Meaning |
|---|---|---|
| `aws:region` | yes | Region (`us-east-1`). |
| `authIssuer` | yes | `AUTH_ISSUER` (`iss` of access tokens) for `auth` and every verifier. |
| `authAudience`, `authCookieSameSite` | no | `AUTH_AUDIENCE` (default `waba-watchdog`); refresh cookie SameSite (default `Strict`; `None` while app and API are on different sites). |
| `sesFromAddress` | yes | `auth` Lambda `SES_FROM_ADDRESS`; IAM `ses:SendEmail` only from this address. SES sandbox/production: `docs/runbooks/auth.md`. |
| `sesCreateIdentity` | no | Create the SES domain identity (Easy DKIM) of `sesFromAddress` (default `false`; `true` in dev, which owns it per account). Output `sesDkimRecords`: the CNAMEs a human adds at the DNS host. |
| `authSigningKey`, `authCodeKey` (secrets) | yes | SSM `auth_signing_key`, `auth_code_key` (`auth` only). `make auth-keygen`. |
| `authVerificationKeys` (secret) | yes | SSM `auth_verification_keys` (every verifier). Rotation: `docs/runbooks/auth.md`. |
| `checkoutBindingKey` (secret) | yes | SSM `checkout_binding_key` (`billing` only): HMAC key that signs the Workspace id in checkout `custom_data`, so a webhook can only bind a Subscription to the Workspace that started the checkout. 32+ chars (`openssl rand -hex 32`). Rotation: `docs/runbooks/paddle-setup.md`. Required, since a placeholder would let anyone sign. |
| `paddlePriceIds` | yes | `billing` `PADDLE_PRICE_IDS` (all ten `<plan>_<cycle>=pri_...`, `docs/runbooks/paddle-setup.md`). Deployed `billing` always uses Paddle (`PAYMENTS_PROVIDER=paddle`). |
| `paddleApiKey`, `paddleWebhookSecret` (secrets) | yes | SSM `paddle_api_key`, `paddle_webhook_secret` (`billing` only). The webhook secret is required, since a placeholder would let anyone sign a webhook. |
| `llmBaseUrl` | no | AI Lint model (ticket 36, ADR-0007): base URL of any OpenAI-compatible Chat Completions API, `templates` `LLM_BASE_URL` (e.g. `https://generativelanguage.googleapis.com/v1beta/openai`). Unset = AI Lint unavailable (the app says so; rule Lint still works). Needs `llmApiKey`. |
| `llmApiKey` (secret) | with `llmBaseUrl` | SSM `llm_api_key` (`templates` only): the provider API key. Ours, users never bring keys. Set a spend cap at the provider. |
| `llmModel`, `llmJsonSchema` | no | `LLM_MODEL` (default `gemini-2.5-flash-lite`, a cheap model); `LLM_JSON_SCHEMA` (default `true`: the answer's JSON Schema goes as `response_format`; `false` for providers that reject it, the prompt still asks for the same JSON). |
| `metaAppId`, `metaConfigId` | no | Tech Provider Data Mode (ticket 41, `docs/runbooks/meta-tech-provider.md`): the product's Meta App ID (`ingest` `META_APP_ID`, app build `NEXT_PUBLIC_META_APP_ID`, which also adds the Facebook JS SDK hosts to the app CSP) and the Embedded Signup configuration id (app build `NEXT_PUBLIC_META_CONFIG_ID`). Public. Unset = Tech Provider hidden and unavailable. Set together with the two secrets below. |
| `metaAppSecret`, `metaWebhookVerifyToken` (secrets) | with `metaAppId` | SSM `meta_app_secret` (code exchange, app webhook signatures) and `meta_webhook_verify_token` (handshake of `<apiUrl>/webhooks/meta/tech-provider`), `ingest` only. |
| `telegramBotUsername` | no | Telegram Channels (ticket 25): the product bot's username from @BotFather, without `@` (`alerts` `TELEGRAM_BOT_USERNAME`; the app links a chat with `https://t.me/<username>?start=<code>`). Public. Unset = Telegram Channels unavailable (the app says so). Set together with `telegramBotToken`. Steps: `docs/runbooks/third-party-setup.md` item 19. |
| `telegramBotToken` (secret) | with `telegramBotUsername` | SSM `telegram_bot_token` (`alerts` only): the bot token. Keep the bot without a webhook: chat linking reads `getUpdates`. |
| `paddleEnvironment` | no | `sandbox` (default) or `production`: `billing` `PADDLE_ENV` and app build `NEXT_PUBLIC_PADDLE_ENV`. |
| `paddleClientToken` | no | Paddle.js client-side token (public, `test_...` / `live_...`): app build `NEXT_PUBLIC_PADDLE_CLIENT_TOKEN`. Unset = checkout unavailable. |
| `appUrl` | no | `billing` `APP_URL` (checkout success URL); default the app Pages URL. |
| `corsAllowedOrigins` | no | Extra origins for the edge Worker CORS list and `auth` `AUTH_ALLOWED_ORIGINS` (CSRF origin check); the app and admin Pages origins are added to both automatically. Leave unset: a `localhost` origin in a deployed stack trusts any local web app on that port with credentials. Local dev goes through `make edge-dev`. Lambdas set no CORS headers. |
| `cipherMasterKeys` (secret) | yes | SSM `/waba-watchdog/<stack>/cipher_master_keys`, keyring `"<v>:<base64 32 B>"`. Rotation: prepend `2:<new>,` and `pulumi up`. Different per stack. |
| `phoneHashKey` (secret) | yes | SSM `phone_hash_key` (`ingest` only): HMAC key of the Recipient Hash that replaces recipient phone numbers, `"<v>:<base64 32 B>"`. Different per stack. Rotation and loss: `docs/runbooks/phone-hash-key.md`. |
| `budgetEnabled`, `budgetEmail`, `budgetLimitUsd` | email if enabled | Monthly cost budget (default $1), alerts on actual and forecast > 100%. Account-wide, so only `dev` creates it. AWS Budgets: first 2 budgets free. Confirm the subscription email. |
| `appEnv` | no | `APP_ENV` (default = stack name). |
| `tableDeletionProtection`, `tablePointInTimeRecovery` | no | Default on (a new stack or a lost config line stays safe); `dev` opts out. Deletion protection also sets Pulumi `protect` on the table, so `pulumi destroy` and a replacing change stop. |
| `alarmEmail` | no | Email for DLQ alarms (one CloudWatch alarm per DLQ, `docs/runbooks/dlq.md`); default `budgetEmail`. Confirm the SNS subscription email. |
| `lambdaReservedConcurrency` | no | Reserved concurrency per domain, `{"*": <default>, "<domain>": <n>}`. See "Concurrency" below. Unset = none. |
| `cloudflareAccountId` | for the edge | Creates the edge Worker. Without it the stack has no Worker (warning). API token from env `CLOUDFLARE_API_TOKEN`. |
| `edgeRateLimitNamespaceId` | for the edge | Workers Rate Limiting namespace id, unique per Cloudflare account (`1001` dev, `1002` prod). |
| `edgeHostname`, `cloudflareZoneId` | no | Custom domain (`api.<domain>`) for the Worker; else workers.dev only. |
| `cloudflareWorkersSubdomain` | for workers.dev | Account workers.dev subdomain; gives the API URL (billing `WORKSPACE_API_URL`, frontends `*_API_URL`). `apiUrl` overrides. |
| `adminEmails` | with Cloudflare | Comma separated emails allowed through Access to the admin portal (one-time PIN by email). |
| `accessCreateOtpLogin` | no | Create the account's one-time PIN login method (one per account: `true` in dev, `false` in prod). |
| `pagesProjectNames` | no | `{app, admin, landing}`; default `waba-watchdog-<stack>-app` / `-admin` / `waba-watchdog-<stack>` (prod: `waba-watchdog-app`, `waba-watchdog-admin`, `waba-watchdog`, the frontends' default URLs). |
| `sentryDsnBackend`, `sentryDsnApp`, `sentryDsnAdmin`, `sentryDsnLanding` | no | Sentry DSNs (public values). Backend: `SENTRY_DSN` on every Lambda; frontends: `*_SENTRY_DSN` build env. Environment tag = `APP_ENV`, release = `waba-watchdog@<git sha>` (`SENTRY_RELEASE` env overrides). Unset = off. |
| `ga4MeasurementId`, `posthogKey`, `posthogHost`, `clarityProjectId`, `googleSiteVerification` | no | Analytics ids for the app and landing builds (ticket 15). |
| `appBuildEnv`, `adminBuildEnv`, `landingBuildEnv` | no | Extra public build env per site (object), e.g. `NEXT_PUBLIC_AUTH_API_URL` / `VITE_AUTH_API_URL` when auth is not on the API URL. Never secrets: inlined into JS. |
The budget has a few hours of delay; it is an alarm, not a cap.

After the first deploy: open the admin `pages.dev` URL, Access asks for an email and sends a code; only `adminEmails` get in. The first API call then sends the browser once more through Access for the API host and back (third-party cookie until a custom domain: `edge/README.md`). App and landing are public. Pages URLs: `pulumi stack output pages`.

## Smoke test

`make smoke STACK=dev` reads `functionUrls` from the stack outputs and sends each domain's `smoke` request signed SigV4 (service `lambda`) with your credentials. `ok` = the Lambda answered with the expected status (ingest: 404 for an unknown connection, after reading the keyring from SSM; workspace: 401 from `GET /workspace` without a token, after reading its verification keys from SSM; auth: 403 `csrf_rejected` from `POST /auth/refresh` without the CSRF header, after reading its keys from SSM; alerts: 401 from `GET /alerts` without a token). A `403` means IAM/SigV4 rejected the call before the Lambda. Logs: `aws logs tail /aws/lambda/waba-watchdog-dev-<domain> --follow`.

The edge Worker calls the Function URLs as IAM user `waba-watchdog-<stack>-edge-invoker`: `lambda:InvokeFunctionUrl` (condition `lambda:FunctionUrlAuthType=AWS_IAM`) and `lambda:InvokeFunction` (condition `lambda:InvokedViaFunctionUrl=true`, needed for URLs created since Oct 2025) on the routed functions only. The deployer's admin identity already has both. Worker docs: `edge/README.md`.

## DynamoDB access per Lambda

Each domain lists its entity tables (`tables` in `src/domains.ts`, infra-db `Entity::TABLE` names, `read` or `readwrite`). The role gets DynamoDB actions on the table and its indexes only with `ForAllValues:StringLike` on `dynamodb:LeadingKeys` = `<entity>#*` (infra-db starts every partition key with `<entity>#`, ADR-0002). So `ingest` (public webhooks) cannot read or write `auth_*` or `billing_*` items. `make deploy-test` fails when a crate (or a feature or infra module it depends on) declares an entity that its domain does not list. After a change, `make smoke` and one sign-in plus one admin page show an `AccessDeniedException` in the logs if a grant is missing.

## Concurrency

Dev and prod share one AWS account, so one regional concurrency pool. `lambdaReservedConcurrency` caps each function (flood on the public dev URL, spend) and keeps that much for it. It is free. AWS keeps at least 100 unreserved, so it only works when the account limit is at least 100 + the sum of all reservations:

```sh
aws lambda get-account-settings --query 'AccountLimit.ConcurrentExecutions'
```

New accounts may show 10: then leave it unset (the deploy would fail) and ask for a quota increase (Service Quotas, "Concurrent executions", free). With 1000: dev `{"*": 2}`, prod for example `{"*": 10, "ingest": 50, "auth": 20}`.

## Preview without AWS

`pulumi preview` needs artifacts and credentials. The mock tests cover the resource shape without either: `make deploy-lint deploy-test`.

## Destroy

```sh
make deploy-destroy STACK=dev
```

`prod` has table deletion protection and Pulumi `protect`: set `tableDeletionProtection: false` and `pulumi up` first (that lifts both). SSM parameters and log groups are deleted with the stack; DLQ messages are lost.
