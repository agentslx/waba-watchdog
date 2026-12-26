# WABA Watchdog

Independent watchdog for WhatsApp Business Cloud API accounts: early warnings on template Reclassification, spend and delivery problems. Design: `docs/design.md`, glossary: `CONTEXT.md`, decisions: `docs/adr/`.

## Quickstart (backend)

Needs Rust 1.91+ (`rustup`). For Lambda builds also `cargo-lambda` and `zig`.

```sh
make dev     # ingest Lambda as a local server on http://127.0.0.1:8081
make dev-workspace  # workspace API on :8082 with dev-only auth (no Clerk keys)
make test    # all tests
make lint    # fmt check, clippy -D warnings, domain layer check
```

Try the Meta webhook verification (dev token is `dev-verify-token`, override with `META_WEBHOOK_VERIFY_TOKEN`):

```sh
curl 'http://127.0.0.1:8081/webhook?hub.mode=subscribe&hub.verify_token=dev-verify-token&hub.challenge=42'
# -> 42
```

Other features: `make dev FEATURE=<name>`. Build a Lambda zip: `make lambda FEATURE=ingest` (output in `backend/target/lambda/ingest/`). The same binary runs under Lambda when `AWS_LAMBDA_RUNTIME_API` is set; try it locally with `cd backend && cargo lambda watch`.

Logs are JSON lines; set level with `RUST_LOG` (default `info`).

Backend conventions: `backend/CLAUDE.md`.
