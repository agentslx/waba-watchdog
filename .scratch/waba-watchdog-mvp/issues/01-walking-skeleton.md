# 01 — Walking skeleton: runtime, ingest GET verify, CI, rules

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A runnable backend workspace with one Lambda (`ingest`) answering Meta's webhook GET verification (hub.challenge echoed when hub.verify_token matches a configured token), running both as a local server and as a Lambda binary. Project rules and CI exist so every later ticket follows the same architecture.

**Blocked by:** None — can start immediately

**Status:** ready-for-agent

- [ ] Cargo workspace with shared/entities, shared/modules, features/<domain> layout per design; `runtime` module runs the same axum router locally or under `lambda_http`
- [ ] `ingest` feature in clean-architecture layout (presentation / domain / data); GET verify returns challenge on match, 403 otherwise
- [ ] Structured JSON logging via `observability` module
- [ ] `make dev` starts the local server; README quickstart
- [ ] CI (GitHub Actions): fmt, clippy, tests, and a check that fails if any `domain` crate depends on an infra crate
- [ ] Root CLAUDE.md rules (layers, dependency direction, single-table rules, i18n rule, TDD for domain, no secrets) + AGENTS.md symlink + short per-area CLAUDE.md for backend
- [ ] Seam-1 style test: HTTP request in → response out
