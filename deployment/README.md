# deployment

Pulumi (TypeScript) program for the backend: one DynamoDB table, one Lambda per domain with an `AWS_IAM` Function URL, the SNS event bus with filtered subscriptions + DLQs, EventBridge Scheduler (group + role), SSM SecureString secrets, 14-day log groups and the $1 AWS Budgets alarm; plus the Cloudflare edge Worker (`edge/`) with its IAM invoker user. Stacks: `dev`, `prod` (one AWS account). Design: `docs/design.md` section 2, ADRs 0001-0004.

Nothing here has a fixed monthly cost: no customer-managed KMS key, no NAT, no API Gateway, no Secrets Manager. SQS queues are only dead-letter targets (no Lambda pollers), so they make no requests while idle.

## Layout

| Path | What |
|---|---|
| `src/domains.ts` | **Domain list.** One entry = one Lambda: name, env, table access, publishes, secrets, subscribed event types, schedules, smoke request. |
| `src/backend.ts` | All resources, built from the domain list. |
| `src/edge.ts` | Edge Worker: IAM invoker user + key, Cloudflare Worker script + bindings, workers.dev, optional custom domain. Route table from `routes` in the domain list. |
| `src/edge-bundle.ts` | Worker bundle path (`edge/dist/index.js`, `EDGE_BUNDLE` overrides) and settings read from `edge/wrangler.jsonc`. |
| `src/artifacts.ts` | Artifact path: `deployment/dist/<domain>/bootstrap.zip` (`LAMBDA_ARTIFACTS_DIR` overrides). |
| `index.ts` | Reads stack config, checks artifacts exist, calls `createBackend`. |
| `scripts/build-lambdas.ts` | `cargo lambda build --release --arm64 -p <d> --bin <d> --output-format zip` per domain. |
| `scripts/smoke.ts` | SigV4-signed request to each Function URL. |
| `test/backend.test.ts` | Pulumi mock tests (`make deploy-test`, also in CI). |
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

Every Lambda gets `APP_ENV`, `RUST_LOG=info` and (unless `table: "none"`) `DYNAMODB_TABLE`. A new secret name goes into `secrets` in the same file (value from a Pulumi config secret). Schedules invoke the Lambda with `{"schedule": "<name>", ...input}`; `infra-runtime` does not dispatch schedule events yet (ticket 04 Comments), so the first domain with a schedule adds that arm.

## Prerequisites

- Node >= 22.23 and pnpm (`make deploy-install`).
- Pulumi CLI (`brew install pulumi`).
- Rust toolchain + `cargo-lambda` (`brew install cargo-lambda/tap/cargo-lambda`), plus a cross-compiler for arm64 Linux, one of:
  - `brew install zig` (default `cargo lambda` compiler), or
  - Docker running and `CARGO_LAMBDA_FLAGS='--compiler cross'` (env for `make deploy-build` / `make deploy`).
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
| `authSigningKey`, `authCodeKey` (secrets) | yes | SSM `auth_signing_key`, `auth_code_key` (`auth` only). `make auth-keygen`. |
| `authVerificationKeys` (secret) | yes | SSM `auth_verification_keys` (every verifier). Rotation: `docs/runbooks/auth.md`. |
| `corsAllowedOrigins` | yes | Edge Worker CORS origins (app + admin), `auth` `AUTH_ALLOWED_ORIGINS` (CSRF origin check), and `workspace` `CORS_ALLOWED_ORIGINS` until its CorsLayer is removed. |
| `cipherMasterKeys` (secret) | yes | SSM `/waba-watchdog/<stack>/cipher_master_keys`, keyring `"<v>:<base64 32 B>"`. Rotation: prepend `2:<new>,` and `pulumi up`. Different per stack. |
| `budgetEnabled`, `budgetEmail`, `budgetLimitUsd` | email if enabled | Monthly cost budget (default $1), alerts on actual and forecast > 100%. Account-wide, so only `dev` creates it. AWS Budgets: first 2 budgets free. Confirm the subscription email. |
| `appEnv` | no | `APP_ENV` (default = stack name). |
| `tableDeletionProtection`, `tablePointInTimeRecovery` | no | Default off; on in `prod`. |
| `cloudflareAccountId` | for the edge | Creates the edge Worker. Without it the stack has no Worker (warning). API token from env `CLOUDFLARE_API_TOKEN`. |
| `edgeRateLimitNamespaceId` | for the edge | Workers Rate Limiting namespace id, unique per Cloudflare account (`1001` dev, `1002` prod). |
| `edgeHostname`, `cloudflareZoneId` | no | Custom domain (`api.<domain>`) for the Worker; else workers.dev only. |
The budget has a few hours of delay; it is an alarm, not a cap.

## Smoke test

`make smoke STACK=dev` reads `functionUrls` from the stack outputs and sends each domain's `smoke` request signed SigV4 (service `lambda`) with your credentials. `ok` = the Lambda answered with the expected status (ingest: 404 for an unknown connection, after reading the keyring from SSM; workspace: 200 from the public `POST /workspace/email-check`; auth: 403 `csrf_rejected` from `POST /auth/refresh` without the CSRF header, after reading its keys from SSM). A `403` means IAM/SigV4 rejected the call before the Lambda. Logs: `aws logs tail /aws/lambda/waba-watchdog-dev-<domain> --follow`.

The edge Worker calls the Function URLs as IAM user `waba-watchdog-<stack>-edge-invoker`: `lambda:InvokeFunctionUrl` (condition `lambda:FunctionUrlAuthType=AWS_IAM`) and `lambda:InvokeFunction` (condition `lambda:InvokedViaFunctionUrl=true`, needed for URLs created since Oct 2025) on the routed functions only. The deployer's admin identity already has both. Worker docs: `edge/README.md`.

## Preview without AWS

`pulumi preview` needs artifacts and credentials. The mock tests cover the resource shape without either: `make deploy-lint deploy-test`.

## Destroy

```sh
make deploy-destroy STACK=dev
```

`prod` has table deletion protection: turn `tableDeletionProtection` off and `pulumi up` first. SSM parameters and log groups are deleted with the stack; DLQ messages are lost.
