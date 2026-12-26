# Dev entry points. CI runs the same targets.
CARGO := cd backend && cargo
FEATURE ?= ingest

# Local-only dev token. Real tokens come from env / SSM, never from code.
export META_WEBHOOK_VERIFY_TOKEN ?= dev-verify-token

.PHONY: dev test lint fmt lambda notify-test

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

## Send a localized test notification: make notify-test CHANNEL=slack LOCALE=vi
## (env per Channel: see backend/tools/notify-test/src/main.rs).
CHANNEL ?= slack
LOCALE ?= en
notify-test:
	$(CARGO) run -q -p notify-test -- $(CHANNEL) $(LOCALE)

## Build one feature as an arm64 Lambda (needs cargo-lambda + zig).
lambda:
	cd backend && cargo lambda build --release --arm64 -p $(FEATURE)
