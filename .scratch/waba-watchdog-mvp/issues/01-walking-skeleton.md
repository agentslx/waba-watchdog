# 01 — Walking skeleton: runtime, ingest GET verify, CI, rules

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A runnable backend workspace with one Lambda (`ingest`) answering Meta's webhook GET verification (hub.challenge echoed when hub.verify_token matches a configured token), running both as a local server and as a Lambda binary. Project rules and CI exist so every later ticket follows the same architecture.

**Blocked by:** None — can start immediately

**Status:** done

- [x] Cargo workspace with shared/entities, shared/modules, features/<domain> layout per design; `runtime` module runs the same axum router locally or under `lambda_http`
- [x] `ingest` feature in clean-architecture layout (presentation / domain / data); GET verify returns challenge on match, 403 otherwise
- [x] Structured JSON logging via `observability` module
- [x] `make dev` starts the local server; README quickstart
- [x] CI (GitHub Actions): fmt, clippy, tests, and a check that fails if any `domain` crate depends on an infra crate
- [x] Root CLAUDE.md rules (layers, dependency direction, single-table rules, i18n rule, TDD for domain, no secrets) + AGENTS.md symlink + short per-area CLAUDE.md for backend
- [x] Seam-1 style test: HTTP request in → response out

## Comments

Built: Cargo workspace `backend/` (`shared-entities`, `infra-runtime`, `infra-observability`, feature `ingest`), `GET /webhook` verify with 5 Seam-1 tests, Makefile (`dev`/`test`/`lint`/`fmt`/`lambda`), CI (`.github/workflows/ci.yml` runs `make lint` + `make test`, Rust 1.91.1), root rules in `CLAUDE.md` + `AGENTS.md` symlink, `backend/CLAUDE.md`, README. Verified locally as server and under `cargo lambda watch`.

Decisions later tickets must follow:
- Crate names: infra modules `infra-<name>` (the layer check depends on this prefix), features = domain name = binary name, shared entities `shared-entities`. All versions in `[workspace.dependencies]`.
- Feature shape: `src/lib.rs` `pub fn app(Config) -> Router` is the composition root; `main.rs` only inits observability, reads `Config::from_env`, calls `infra_runtime::App::new(name, router).local_port(N).run()`. Ports: ingest 8081, next 8082...
- Repository traits in `domain/repositories.rs`, `#[async_trait]`, `Send + Sync`, held as `Arc<dyn _>` in `AppState`.
- Tests in `features/<x>/tests/`, using `infra_runtime::testing::{get, send}` (dev-dep feature `testing`). No tests inside `src/domain/`.
- Layer rule enforced by `backend/scripts/check-layers.sh` (grep of `src/domain/**` and `shared/entities`).
- Request logs carry path only, never query strings (secrets).
- Non-HTTP events (ticket 04): extend `infra_runtime::App` (see module doc), keep `App::run` as the only entry.
- Ticket 03: route becomes per connection; replace `ConfiguredVerifyTokenRepository` and `META_WEBHOOK_VERIFY_TOKEN`.
- `make lambda` needs `zig` installed (not installed on this machine yet).
