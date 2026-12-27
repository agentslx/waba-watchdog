# SaaS Template

Design: `docs/design.md`. Glossary: `CONTEXT.md`. Decisions: `docs/adr/`.

Built on the generic SaaS template. Generic fixes (shared modules, auth, workspace, billing, admin, shells, edge, deployment, CI, rules) go to the template repo first and arrive here as merges from git remote `upstream` (`docs/runbooks/template-upstream.md`). In the template itself keep everything generic: no product names, features or copy.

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
- **External ids are strings** end to end (provider ids such as Paddle `sub_...`, OIDC `sub`, our UUIDs). Never parse them to numbers.
- **TDD.** Domain logic is written test-first (red -> green). Tests check behavior at seams only (Seam 1: Lambda handler; Seam 2: dense domain use cases; Seam 3: module contract suites), never internals or key layouts.
- **No secrets in code**, fixtures excepted (clearly fake values). Secrets come from env locally and SSM in AWS. Never log tokens, secrets or query strings that carry them.
- **i18n (frontend).** Every UI change ships all locales in the same change: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi` (admin: `en`, `vi`). Professional tone, no machine-literal phrasing. Glossary terms marked never-translated (product name, brand names, ...) stay as is. No literal UI strings in components.
