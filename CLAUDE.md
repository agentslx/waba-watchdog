# WABA Watchdog

Design: `docs/design.md`. Glossary: `CONTEXT.md`. Decisions: `docs/adr/`.

## Agent skills

### Issue tracker

Local markdown files under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: root `CONTEXT.md` + `docs/adr/`. See `docs/agents/domain.md`.

## Global rules

- **Glossary.** Use `CONTEXT.md` terms in code, docs, tests and UI. Avoid the listed synonyms.
- **Commands.** `make dev`, `make test`, `make lint` (fmt + clippy `-D warnings` + layer check). CI runs `make lint` and `make test`; both must pass before commit. Frontend: `make fe-lint`, `make fe-test`, `make fe-e2e` (rules in `frontend/CLAUDE.md`). Deployment: `make deploy-lint`, `make deploy-test` (Pulumi mocks); `make deploy STACK=dev`, `make smoke` (`deployment/README.md`). Edge Worker: `make edge-lint`, `make edge-test`, `make edge-dev` (`edge/README.md`).
- **Layers (backend).** Each feature: `presentation` -> `domain` <- `data`. `domain` (and `shared/entities`) depends on no infra crate (`infra-*`), no web/AWS crate, no I/O, and not on its own `data`/`presentation`/`config`. Repository traits live in `domain`, impls in `data`. Enforced by `backend/scripts/check-layers.sh`. Details: `backend/CLAUDE.md`.
- **Infra modules.** Every infra concern is one crate `backend/shared/modules/<name>` (package `infra-<name>`) holding the trait and all impls; impls behind cargo features. Features never call AWS SDKs directly (ADR-0001).
- **Storage (ADR-0002).** One DynamoDB table, reached only through the per-entity tables API. Allowed: get by key, query partition + sort range, query declared index, conditional put, atomic add, transaction (<=100 items). No scans, no free filters. `PK`/`SK`/`GSI*` and entity prefixes exist only inside the DynamoDB impl; never in feature code or tests. Children keyed under their parent.
- **Meta ids are strings** end to end (`message_template_id`, `wamid`, phone ids, WABA ids). Never parse them to numbers.
- **TDD.** Domain logic is written test-first (red -> green). Tests check behavior at seams only (Seam 1: Lambda handler; Seam 2: dense domain use cases; Seam 3: module contract suites), never internals or key layouts.
- **Sub-agent done = verified.** Any sub-agent reporting done must have run `make lint` (or `make fe-lint` for frontend) and the scoped `make test` / `make fe-test`, and paste the tail of both in its report. Backend work must be `cargo fmt` clean and clippy `-D warnings` clean; a long test helper that trips `clippy::too_many_arguments` gets `#[allow]` with a comment, not a refactor. Frontend work must pass `pnpm i18n:check` (no unused catalog keys, all 6 locales present). Do not touch files outside your task's scope, especially shared test mocks (`test/mock-api.ts`) — leave them lint-clean. Changing a **shared UI component, wire shape, or `shared/entities` field** means every consumer's tests can break: run the FULL `make fe-test` (all packages, including admin) plus the e2e specs that touch the changed areas, not only the scoped vitest file; for a `shared/entities` change, re-run every crate whose tests construct that type.
- **No secrets in code**, fixtures excepted (clearly fake values). Secrets come from env locally and SSM in AWS. Never log tokens, secrets or query strings that carry them.
- **i18n (frontend).** Every UI change ships all locales in the same change: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi` (admin: `en`, `vi`). Professional tone, no machine-literal phrasing. Glossary terms marked never-translated (product name, Meta, WhatsApp, WABA, BSP, ...) stay as is. No literal UI strings in components.
- **Advisory only.** The product analyzes, alerts and suggests. It never acts on customer systems.
