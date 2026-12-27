# Dev entry points. CI runs the same targets.
CARGO := cd backend && cargo
FEATURE ?= ingest

# Local-only fake cipher keyring (`<version>:<base64 32 bytes>`). Real keys
# come from SSM (`SSM_PREFIX`), never from code.
export CIPHER_MASTER_KEYS ?= 1:QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=
# Local-only fake checkout binding key (billing, `docs/runbooks/paddle-setup.md`).
export CHECKOUT_BINDING_KEY ?= fake-local-checkout-binding-key-0000000000

# Local-only fake Recipient Hash key (`<version>:<base64 32 bytes>`), ingest.
# Real key: SSM `phone_hash_key` (docs/runbooks/phone-hash-key.md).
export PHONE_HASH_KEY ?= 1:UFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFA=

# Local-only fake auth keys (docs/runbooks/auth.md): Ed25519 signing key, its
# public key, code HMAC key. Real ones: `make auth-keygen`, stored in SSM.
export AUTH_SIGNING_KEY ?= local1:MC4CAQAwBQYDK2VwBCIEIAKYrS8PZcUm0+9qTkENj4sjWOGlbN7GpS2QJKVN7K6C
export AUTH_VERIFICATION_KEYS ?= local1:ThmABKUueHfBfBT5luHMUQ1JdnzI9Qf4DzZtAi8xsg4=
export AUTH_CODE_KEY ?= ZmFrZS1sb2NhbC1hdXRoLWNvZGUta2V5LTMyYnl0ZXM=
export AUTH_ISSUER ?= http://localhost:8085
export AUTH_AUDIENCE ?= waba-watchdog
# Local APIs accept dev tokens by default (app/admin `fe-dev*` use dev auth).
# `DEV_AUTH_MODE=jwt` makes them verify real access tokens from `make dev-auth`.
DEV_AUTH_MODE ?= dev

# In AWS only the edge Worker sets CORS. Local servers add a dev-only CORS
# layer for these origins (app :3000/:3001, admin :5173) so the frontends can
# call them directly (`infra_runtime::dev_cors`; refused with APP_ENV=prod and
# on Lambda). Behind `make edge-dev` it is not needed.
DEV_CORS ?= http://localhost:3000,http://localhost:3001,http://localhost:5173
dev dev-workspace dev-billing dev-admin dev-auth dev-spend dev-templates dev-alerts: export DEV_CORS_ORIGINS ?= $(DEV_CORS)

# DynamoDB Local from compose.yaml. The DynamoDB contract suite runs only when
# DYNAMODB_ENDPOINT is set (CI sets it; locally use `make test-dynamodb`).
DYNAMODB_LOCAL := http://localhost:8000

.PHONY: dev dev-workspace dev-billing dev-admin dev-auth dev-spend dev-templates dev-alerts make-admin auth-keygen db test test-dynamodb lint fmt lambda notify-test seed replay

## Run one feature as a local server (FEATURE=ingest by default, dev auth for /connections).
## Starts DynamoDB Local first if Docker runs. Meta Graph API: META_GRAPH_URL (default graph.facebook.com).
dev:
	-@$(MAKE) --no-print-directory db
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p $(FEATURE) --bin $(FEATURE)

## Create a Meta App Connection in DynamoDB Local; prints callback URL + verify token.
## Needs META_APP_SECRET (optional PUBLIC_BASE_URL). No Docker: `META_APP_SECRET=... make dev`.
seed:
	cd backend && DYNAMODB_ENDPOINT=$${DYNAMODB_ENDPOINT:-$(DYNAMODB_LOCAL)} cargo run -q -p ingest --bin seed-connection

## Sign and POST webhook fixtures: `make replay URL=<callback-url>` (needs META_APP_SECRET).
replay:
	backend/scripts/replay-webhooks.sh "$(URL)"

## Start DynamoDB Local (Docker) on $(DYNAMODB_LOCAL).
db:
	docker compose up -d dynamodb

test:
	$(CARGO) test --workspace --all-features

## Contract suites against DynamoDB Local (run `make db` first): db, and the
## modules that own a table (flags, health, audit).
DYNAMODB_ENDPOINT ?= $(DYNAMODB_LOCAL)
test-dynamodb:
	cd backend && DYNAMODB_ENDPOINT=$(DYNAMODB_ENDPOINT) cargo test -p infra-db --features dynamodb --test contract
	cd backend && DYNAMODB_ENDPOINT=$(DYNAMODB_ENDPOINT) cargo test -p infra-flags -p infra-health -p infra-audit --test contract

## fmt check + clippy (warnings are errors) + domain layer rule (and its self-test).
lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings
	backend/scripts/check-layers.sh --self-test
	backend/scripts/check-layers.sh

fmt:
	$(CARGO) fmt --all

## Send a localized test notification: make notify-test CHANNEL=slack LOCALE=vi
## (env per Channel: see backend/tools/notify-test/src/main.rs).
CHANNEL ?= slack
LOCALE ?= en
notify-test:
	$(CARGO) run -q -p notify-test -- $(CHANNEL) $(LOCALE)

## auth API on :8085 (email code login). No SES locally: codes are printed to the log.
dev-auth:
	cd backend && cargo run -p auth --bin auth

## Grant the platform admin role: make make-admin EMAIL=ops@example.com [REMOVE=1 | RESET_MFA=1].
## The admin enrolls TOTP at the first admin portal sign-in. RESET_MFA=1 removes a lost TOTP factor.
## DynamoDB Local by default (`make db`); AWS: DYNAMODB_TABLE=<table> + SSM_PREFIX (cipher keys) with AWS credentials.
make-admin:
	@test -n "$(EMAIL)" || (echo "usage: make make-admin EMAIL=you@example.com [REMOVE=1 | RESET_MFA=1]" && exit 2)
	cd backend && if [ -z "$$DYNAMODB_TABLE" ]; then export DYNAMODB_ENDPOINT=$${DYNAMODB_ENDPOINT:-$(DYNAMODB_LOCAL)}; fi; \
	  cargo run -q -p auth --bin make-admin -- "$(EMAIL)" $(if $(REMOVE),--remove) $(if $(RESET_MFA),--reset-mfa)

## Print a new access token key pair + code key (KID defaults to today). Needs openssl 3.
KID ?= $(shell date +%Y%m%d)
auth-keygen:
	@der=$$(openssl genpkey -algorithm ed25519 -outform DER | base64 | tr -d '\n') && \
	  echo "authSigningKey       $(KID):$$der" && \
	  echo "authVerificationKeys $(KID):$$(echo $$der | base64 -d | openssl pkey -inform DER -pubout -outform DER | tail -c 32 | base64)" && \
	  echo "authCodeKey          $$(openssl rand -base64 32)"

## workspace API on :8082 with the dev-only auth mode (refused when APP_ENV=prod).
dev-workspace:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p workspace

## billing API on :8083 (dev auth; reads the Workspace from the workspace API on :8082, run `make dev-workspace` too).
dev-billing:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p billing

## admin API on :8084 with the dev-only auth mode. It reads the workspace tables, so point both at
## DynamoDB Local to see signed-up users: `make db`, then DYNAMODB_ENDPOINT=http://localhost:8000 for both.
dev-admin:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p admin

## spend API on :8086 (Rate Card versions, admin routes) with the dev-only auth mode. Seeds the repo
## Rate Cards (`backend/features/spend/rate_cards/`) at start.
dev-spend:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p spend

## templates API on :8087 (Lint; dev auth). It finds the caller's Workspace in the workspace tables,
## so point both at the same table (DynamoDB Local: DYNAMODB_ENDPOINT=http://localhost:8000 for both).
dev-templates:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p templates

## alerts API on :8088 (Alerts page; dev auth). Reads the owner and time zone from the workspace tables
## (same table as `make dev-workspace`). No SES locally: Alert emails are printed to the log.
dev-alerts:
	cd backend && AUTH_MODE=$(DEV_AUTH_MODE) cargo run -p alerts

## Build one feature as an arm64 Lambda (needs cargo-lambda + zig).
lambda:
	cd backend && cargo lambda build --release --arm64 -p $(FEATURE)

# ---- Frontend (pnpm workspace in frontend/) ----
PNPM := cd frontend && pnpm

.PHONY: fe-install fe-dev fe-dev-landing fe-dev-admin fe-lint fe-test fe-build fe-e2e

# Dev servers use the dev-only auth mode (no `auth` Lambda, no email); run
# `NEXT_PUBLIC_AUTH_MODE=email make fe-dev` against a local `auth` Lambda (:8085).
# Builds and e2e use the email-code mode (default), e2e against the MSW-mocked
# auth API. Production builds set NEXT_PUBLIC_APP_ENV / VITE_APP_ENV=production,
# which refuses dev mode (docs/runbooks/auth.md).
fe-dev: export NEXT_PUBLIC_AUTH_MODE ?= dev
fe-dev-admin: export VITE_AUTH_MODE ?= dev

# The e2e build gets fake analytics ids (also inherited by its fe-build prerequisite) so
# Playwright can check consent gating; tests stub the provider domains, nothing leaves.
E2E_ANALYTICS_GA4 := G-E2ETEST000
E2E_ANALYTICS_POSTHOG := phc_e2etestkey
E2E_ANALYTICS_CLARITY := e2etest01
fe-e2e: export NEXT_PUBLIC_GA4_MEASUREMENT_ID ?= $(E2E_ANALYTICS_GA4)
fe-e2e: export NEXT_PUBLIC_POSTHOG_KEY ?= $(E2E_ANALYTICS_POSTHOG)
fe-e2e: export NEXT_PUBLIC_CLARITY_PROJECT_ID ?= $(E2E_ANALYTICS_CLARITY)
fe-e2e: export PUBLIC_GA4_MEASUREMENT_ID ?= $(E2E_ANALYTICS_GA4)
fe-e2e: export PUBLIC_POSTHOG_KEY ?= $(E2E_ANALYTICS_POSTHOG)
fe-e2e: export PUBLIC_CLARITY_PROJECT_ID ?= $(E2E_ANALYTICS_CLARITY)
fe-e2e: export PUBLIC_GOOGLE_SITE_VERIFICATION ?= e2e-site-verification
# Fake Paddle.js client token: e2e replaces the Paddle.js CDN script with a stub.
fe-e2e: export NEXT_PUBLIC_PADDLE_CLIENT_TOKEN ?= test_e2e_fake_token
# "Continue with Google" against the MSW fake (MockAuthApi.googleOutcome).
fe-e2e: export NEXT_PUBLIC_AUTH_PROVIDERS ?= google
fe-e2e: export VITE_AUTH_PROVIDERS ?= google
# Meta Embedded Signup (Tech Provider): fake ids; e2e replaces the Facebook JS SDK with a stub.
fe-e2e: export NEXT_PUBLIC_META_APP_ID ?= 1234567890
fe-e2e: export NEXT_PUBLIC_META_CONFIG_ID ?= 9876543210

fe-install:
	$(PNPM) install --frozen-lockfile

## Customer app dev server (http://localhost:3000, RTL preview toggle on the Profile page).
fe-dev:
	$(PNPM) dev

## Landing site dev server (http://localhost:4321, Astro).
fe-dev-landing:
	$(PNPM) dev:landing

## Admin portal dev server (http://localhost:5173, Vite; API from `make dev-admin`).
fe-dev-admin:
	$(PNPM) dev:admin

## i18n key check + ESLint (no literal strings, logical CSS) + typecheck.
fe-lint:
	$(PNPM) i18n:check
	$(PNPM) lint
	$(PNPM) typecheck

fe-test:
	$(PNPM) test

## Static builds: frontend/app/out, frontend/landing/dist, frontend/admin/dist.
fe-build:
	$(PNPM) build

## Playwright smoke per locale against the static builds of app, landing and admin (chromium).
fe-e2e: fe-build
	$(PNPM) e2e

# ---- Deployment (Pulumi TypeScript in deployment/, see deployment/README.md) ----
# State: local files in deployment/.pulumi-state/ (git-ignored, Dropbox-synced).
# Never run two `pulumi up` at once. Passphrase per stack from a file outside
# the repo unless PULUMI_CONFIG_PASSPHRASE(_FILE) is already set.
STACK ?= dev
DEPLOY_ENV := PULUMI_BACKEND_URL=file://$(CURDIR)/deployment/.pulumi-state PULUMI_SKIP_UPDATE_CHECK=1
ifeq ($(PULUMI_CONFIG_PASSPHRASE)$(PULUMI_CONFIG_PASSPHRASE_FILE),)
DEPLOY_ENV += PULUMI_CONFIG_PASSPHRASE_FILE=$(HOME)/.config/waba-watchdog/pulumi-$(STACK).passphrase
endif
DEPLOY := cd deployment && $(DEPLOY_ENV)

.PHONY: deploy-init deploy-install deploy-lint deploy-test deploy-build deploy-preview deploy deploy-pages smoke deploy-destroy

deploy-install:
	cd deployment && pnpm install --frozen-lockfile

## Create a stack once (adds `encryptionsalt` to Pulumi.$(STACK).yaml).
deploy-init:
	$(DEPLOY) pulumi stack init $(STACK) --secrets-provider passphrase

## Typecheck the Pulumi program, scripts and tests.
deploy-lint:
	cd deployment && pnpm typecheck

## Pulumi mock tests (no AWS).
deploy-test:
	cd deployment && pnpm test

## Build every domain Lambda to deployment/dist/<domain>/bootstrap.zip, and the edge Worker bundle.
## Needs zig (`brew install zig`) or CARGO_LAMBDA_FLAGS='--compiler cross' (Docker).
deploy-build: edge-build
	cd deployment && pnpm build:lambdas

deploy-preview: deploy-build
	$(DEPLOY) pulumi preview --stack $(STACK)

## Build + deploy one stack: make deploy STACK=dev (or STACK=prod).
## Order: backend -> edge Worker -> Pages projects + Access (one `pulumi up`),
## then the frontend builds are uploaded to Pages.
deploy: deploy-build
	$(DEPLOY) pulumi up --stack $(STACK)
	$(MAKE) deploy-pages STACK=$(STACK)

## Build app/admin/landing with the stack's public env and upload them to
## Cloudflare Pages (`wrangler pages deploy`). ONLY=app,admin limits the sites.
deploy-pages:
	$(DEPLOY) pnpm deploy:pages --stack $(STACK) $(if $(ONLY),--only $(ONLY))

## Signed SigV4 request to every Function URL of the stack.
smoke:
	$(DEPLOY) pnpm smoke --stack $(STACK)

deploy-destroy:
	$(DEPLOY) pulumi destroy --stack $(STACK)

# ---- Edge Worker (Cloudflare, TypeScript in edge/, see edge/README.md) ----
.PHONY: edge-install edge-dev edge-lint edge-test edge-build

edge-install:
	cd edge && pnpm install --frozen-lockfile

## Worker on http://localhost:8787 proxying to the local backends (unsigned).
edge-dev:
	cd edge && pnpm dev

edge-lint:
	cd edge && pnpm typecheck

## Routing, SigV4, raw body, CORS, rate limit tests in workerd (Miniflare).
edge-test:
	cd edge && pnpm test

## Bundle to edge/dist/index.js (uploaded by Pulumi).
edge-build:
	cd edge && pnpm build
