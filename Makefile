# Dev entry points. CI runs the same targets.
CARGO := cd backend && cargo
FEATURE ?= ingest

# Local-only dev token. Real tokens come from env / SSM, never from code.
export META_WEBHOOK_VERIFY_TOKEN ?= dev-verify-token

.PHONY: dev test lint fmt lambda

## Run one feature as a local server (FEATURE=ingest by default).
dev:
	$(CARGO) run -p $(FEATURE)

test:
	$(CARGO) test --workspace --all-features

## fmt check + clippy (warnings are errors) + domain layer rule.
lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --all-features -- -D warnings
	backend/scripts/check-layers.sh

fmt:
	$(CARGO) fmt --all

## Build one feature as an arm64 Lambda (needs cargo-lambda + zig).
lambda:
	cd backend && cargo lambda build --release --arm64 -p $(FEATURE)

# ---- Frontend (pnpm workspace in frontend/) ----
PNPM := cd frontend && pnpm

.PHONY: fe-install fe-dev fe-lint fe-test fe-build fe-e2e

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
