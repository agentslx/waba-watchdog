# 16 — Pulumi dev stack for the backend

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** One command deploys the backend dev stack to AWS: domain Lambdas built with cargo-lambda, IAM Function URLs, the DynamoDB table, SNS topic + DLQs, scheduler rules, SSM parameters, log retention and a $1 budget alarm. A smoke test passes after deploy.

**Blocked by:** 04, 07

**Status:** ready-for-human (first real deploy + smoke run)

- [x] deployment/ Pulumi (TypeScript), local file state (git-ignored), passphrase secrets provider, stacks dev/prod
- [ ] Builds each feature crate (arm64) and deploys one Lambda per domain
- [x] Function URLs with AWS_IAM auth only
- [x] CloudWatch retention 14 days; AWS Budgets alarm at \$1
- [x] No resources with fixed monthly cost (no customer-managed KMS, no NAT, no API Gateway)
- [ ] Post-deploy smoke test script

## Comments

> **Superseded in parts (2026-12-27, code review SP-09).** The text below is history; where it differs, this note and the code win.
> - Auth env is our own (ticket 43): `AUTH_MODE=jwt`, `AUTH_ISSUER`, `AUTH_AUDIENCE`, secret `auth_verification_keys` on verifiers; `auth` gets signing/code keys and `SES_FROM_ADDRESS`. Config keys `authIssuer`, `authAudience`, `sesFromAddress` (no `clerkIssuer`/`clerkAuthorizedParties`). No Lambda gets CORS env (the edge owns CORS). DynamoDB access is per entity now (`tables` in `deployment/src/domains.ts`).


**Done (agent), not deployed.** Pulumi TypeScript program in `deployment/` (README there). Unticked boxes: the Lambdas were never built (no `zig` on the agent machine, not installed on purpose) and nothing was deployed (no AWS credentials), so the smoke script exists but has never run. `pulumi preview` was run once against a throwaway local stack with fake credentials and dummy zips: 17 resources (29 with a test `billing` entry that subscribes + schedules), no warnings. Mock tests: 11 (`make deploy-test`, CI job `deployment` with `make deploy-lint`).

What exists:
- **Domain list** `deployment/src/domains.ts`: one entry per Lambda (`name`, `env(ctx)`, `table` access, `publishes`, `secrets`, `subscribes` event types, `schedules`, `smoke` request). Admin (08) and billing (09) add one entry each; nothing else changes.
- **Resources** (`src/backend.ts`): table `waba-watchdog-<stack>` (PAY_PER_REQUEST, `PK`/`SK`, `GSI1`/`GSI2` on `GSI<n>PK`/`GSI<n>SK` projection ALL, TTL `_ttl`, same as `infra_db::dynamodb::create_table`); per domain: Lambda `waba-watchdog-<stack>-<domain>` (arm64, provided.al2023, 256 MB, 10 s default), own IAM role (logs on its log group; DynamoDB Get/Query[/Put/Update/Delete/ConditionCheck] on table + indexes; `sns:Publish` if `publishes`; `ssm:GetParameter` on its secrets only; `sqs:SendMessage` on its DLQ), Function URL `AWS_IAM`, log group 14 days. Subscribers/scheduled domains get an SQS DLQ (SSE-SQS, 14 d) used by the SNS subscription redrive policy, the Lambda async DLQ (2 retries) and the schedule target. SNS topic `waba-watchdog-<stack>-events`, filter policy `{"event_type": [...]}` on message attributes. Scheduler group `waba-watchdog-<stack>` + role (permissions only once a schedule exists). SSM SecureString standard tier, AWS-managed key, `/waba-watchdog/<stack>/<name>`. Budget `$1` monthly, actual + forecast alerts (only `dev` creates it: account-wide).
- **Env set per Lambda**: `APP_ENV` (= stack), `RUST_LOG=info`, `DYNAMODB_TABLE`; ingest also `EVENT_BUS_TOPIC_ARN`, `SSM_PREFIX`; workspace `AUTH_MODE=clerk`, `CLERK_ISSUER`, `CLERK_AUTHORIZED_PARTIES`, `CORS_ALLOWED_ORIGINS`. *(Superseded, see the note under Comments.)*
- **Build**: `make deploy-build` = `scripts/build-lambdas.ts` -> `cargo lambda build --release --arm64 -p <d> --bin <d> --output-format zip --lambda-dir deployment/dist` (so ingest's `seed-connection` is not built). `CARGO_LAMBDA_FLAGS='--compiler cross'` for Docker instead of zig; `LAMBDA_ARTIFACTS_DIR` overrides the path. `index.ts` fails early if a zip is missing.
- **State/secrets**: Makefile sets `PULUMI_BACKEND_URL=file://<repo>/deployment/.pulumi-state` (no global `pulumi login`) and `PULUMI_CONFIG_PASSPHRASE_FILE=~/.config/waba-watchdog/pulumi-<stack>.passphrase`. `Pulumi.dev.yaml` / `Pulumi.prod.yaml` are committed without `encryptionsalt` (`make deploy-init STACK=dev` adds it).
- **Runtime**: Pulumi runs the program with `tsx` (`typescript: false`, `nodeargs: --import=tsx` in `Pulumi.yaml`), the same loader as the scripts; Pulumi's bundled ts-node cannot resolve `.js` specifiers.
- **Smoke** `make smoke STACK=dev`: SigV4 (service `lambda`) with the deployer's credentials; ingest `GET /webhooks/meta/smoke-test-unknown` -> 404, workspace `POST /workspace/email-check` -> 200. There is no `/health` route; a domain picks any cheap route that needs no user token.

Human steps: install zig (or use `--compiler cross`), passphrase file, `make deploy-init STACK=dev`, set config *(Superseded, see the note under Comments.)* `clerkIssuer`, `clerkAuthorizedParties`, `budgetEmail`, secret `cipherMasterKeys`, then `make deploy STACK=dev` and `make smoke STACK=dev`; confirm the Budgets email. Exact commands in `deployment/README.md`. Commit the `encryptionsalt` and encrypted config it writes.

Open:
- No KMS statement in the roles: the `aws/ssm` key policy lets principals with `ssm:GetParameter` decrypt. If the first deploy shows `AccessDenied` on KMS, add `kms:Decrypt` with condition `kms:ViaService=ssm.<region>.amazonaws.com`.
- Schedule events: targets send `{"schedule": "<name>", ...}`, but `infra-runtime` has no schedule arm yet (ticket 04); the first domain with a schedule adds it.
- Ticket 17 (Worker) needs an IAM user with `lambda:InvokeFunctionUrl` (check if newer URLs also need `lambda:InvokeFunction`) on `functionNames` ARNs; not created here.
- SES and Cloudflare resources from the spec list belong to later tickets.
- Concurrent `pulumi up` from two machines/worktrees would corrupt the Dropbox-synced state; deploy from the main checkout only.
