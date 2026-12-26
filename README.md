# WABA Watchdog

Independent watchdog for WhatsApp Business Cloud API accounts: early warnings on template Reclassification, spend and delivery problems. Design: `docs/design.md`, glossary: `CONTEXT.md`, decisions: `docs/adr/`.

## Quickstart (backend)

Needs Rust 1.91+ (`rustup`). For Lambda builds also `cargo-lambda` and `zig`.

```sh
make dev     # ingest Lambda as a local server on http://127.0.0.1:8081
make dev-workspace  # workspace API on :8082 with dev-only auth
make dev-auth       # auth API on :8085 (email code login, codes in the log)
make test    # all tests
make lint    # fmt check, clippy -D warnings, domain layer check
```

Try the Meta webhook (fake secret; the server seeds one Meta App Connection and prints its callback URL + verify token):

```sh
META_APP_SECRET=fake-local-secret make dev
curl '<callback-url>?hub.mode=subscribe&hub.verify_token=<verify-token>&hub.challenge=42'   # -> 42
META_APP_SECRET=fake-local-secret make replay URL=<callback-url>                          # signed fixtures -> 200
```

Real Meta app via tunnel: `docs/runbooks/webhook-local-testing.md`.

Other features: `make dev FEATURE=<name>`. Build a Lambda zip: `make lambda FEATURE=ingest` (output in `backend/target/lambda/ingest/`). The same binary runs under Lambda when `AWS_LAMBDA_RUNTIME_API` is set; try it locally with `cd backend && cargo lambda watch`.

Logs are JSON lines; set level with `RUST_LOG` (default `info`).

Backend conventions: `backend/CLAUDE.md`.
