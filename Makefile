# Dev entry points. CI runs the same targets.
CARGO := cd backend && cargo
FEATURE ?= ingest

# Local-only dev token. Real tokens come from env / SSM, never from code.
export META_WEBHOOK_VERIFY_TOKEN ?= dev-verify-token

# DynamoDB Local from compose.yaml. The DynamoDB contract suite runs only when
# DYNAMODB_ENDPOINT is set (CI sets it; locally use `make test-dynamodb`).
DYNAMODB_LOCAL := http://localhost:8000

.PHONY: dev dev-workspace db test test-dynamodb lint fmt lambda notify-test

## Run one feature as a local server (FEATURE=ingest by default). Starts DynamoDB Local first if Docker runs.
dev:
	-@$(MAKE) --no-print-directory db
	$(CARGO) run -p $(FEATURE)

## Start DynamoDB Local (Docker) on $(DYNAMODB_LOCAL).
db:
	docker compose up -d dynamodb

test:
	$(CARGO) test --workspace --all-features

## Contract suite against DynamoDB Local (run `make db` first).
test-dynamodb:
	cd backend && DYNAMODB_ENDPOINT=$(DYNAMODB_LOCAL) cargo test -p infra-db --features dynamodb --test contract

## fmt check + clippy (warnings are errors) + domain layer rule.
lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings
	backend/scripts/check-layers.sh

fmt:
	$(CARGO) fmt --all

## Send a localized test notification: make notify-test CHANNEL=slack LOCALE=vi
## (env per Channel: see backend/tools/notify-test/src/main.rs).
CHANNEL ?= slack
LOCALE ?= en
notify-test:
	$(CARGO) run -q -p notify-test -- $(CHANNEL) $(LOCALE)

## workspace API on :8082 with the dev-only auth mode (no Clerk keys; refused when APP_ENV=prod).
dev-workspace:
	cd backend && AUTH_MODE=dev cargo run -p workspace

## Build one feature as an arm64 Lambda (needs cargo-lambda + zig).
lambda:
	cd backend && cargo lambda build --release --arm64 -p $(FEATURE)

# ---- Frontend (pnpm workspace in frontend/) ----
PNPM := cd frontend && pnpm

.PHONY: fe-install fe-dev fe-lint fe-test fe-build fe-e2e

# Local and CI builds use the dev-only auth mode unless a Clerk key is given
# (docs/runbooks/clerk-setup.md). Production builds set NEXT_PUBLIC_APP_ENV=production,
# which refuses dev mode.
ifeq ($(NEXT_PUBLIC_CLERK_PUBLISHABLE_KEY),)
fe-dev fe-build fe-e2e: export NEXT_PUBLIC_AUTH_MODE ?= dev
endif

fe-install:
	$(PNPM) install --frozen-lockfile

## Customer app dev server (http://localhost:3000, RTL preview toggle in header).
fe-dev:
	$(PNPM) dev

## i18n key check + ESLint (no literal strings, logical CSS) + typecheck.
fe-lint:
	$(PNPM) i18n:check
	$(PNPM) lint
	$(PNPM) typecheck

fe-test:
	$(PNPM) test

## Static export to frontend/app/out.
fe-build:
	$(PNPM) build

## Playwright smoke per locale against the static build (chromium).
fe-e2e: fe-build
	$(PNPM) e2e
