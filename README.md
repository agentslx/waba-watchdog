# saas-template

Generic SaaS foundation, extracted from a real product (ADR-0008). Start a new product from it, and pull later template fixes with git.

What you get:

- **Backend** (Rust on AWS Lambda, arm64): features `auth` (own passwordless email-code login, Google OIDC, rotating refresh cookie, TOTP Two-Step Verification), `workspace` (Profile, Workspace, Members, onboarding), `billing` (Plans, Entitlements, trial, Paddle checkout + webhooks, Discount Codes, founding-member offer, admin overrides), `admin` (operator APIs: users, Workspaces, feature flags, audit log, health). Shared infra modules in `backend/shared/modules/` (db = single-table DynamoDB tables API, event bus = SNS, secrets = SSM, cipher, auth, notifier = SES/Slack/Discord/Telegram, payments = Paddle, i18n = Fluent, runtime, observability = Sentry, clock, http, flags, health, audit, env, aws).
- **Frontend** (pnpm workspace in `frontend/`): `app` (Next.js static export: sign-in/up, onboarding, empty Dashboard placeholder, Plan + pricing, workspace settings, Profile), `admin` (Vite + React operator portal), `landing` (Astro: placeholder marketing page, info and legal pages), shared `ui`, `auth`, `i18n` (6 locales: en, es-419, pt-BR, id, zh-CN, vi; admin en + vi), `plans`, `analytics` (consent-gated GA4/PostHog/Clarity), `monitoring` (Sentry).
- **Edge**: Cloudflare Worker that routes and SigV4-signs calls to the Lambda Function URLs, owns CORS, checks Cloudflare Access for admin paths (`edge/`).
- **Deployment**: Pulumi (TypeScript) for Lambdas, DynamoDB, SNS, Scheduler, SSM, SES, budgets, the Worker, Pages and Access (`deployment/`).
- **CI** (`.github/workflows/ci.yml`), rules for agents and humans (`CLAUDE.md` files), glossary (`CONTEXT.md`), design (`docs/design.md`), ADRs, runbooks, scripts.

## Start a product

```sh
git clone <saas-template repo URL> acme-notes && cd acme-notes
git remote rename origin upstream            # the template stays as `upstream`
git remote add origin <your product repo URL>
scripts/init-project.sh acme-notes "Acme Notes"
make fe-install edge-install deploy-install
make lint test fe-lint fe-test               # all green before the first commit
git commit -am "Init Acme Notes from saas-template"
git push -u origin main
```

`scripts/init-project.sh <slug> "<Product Name>"` renames the project identifiers everywhere (see the script header): `saas-template` (Pulumi project and resource names, DynamoDB table, SSM prefix, Pages/Worker names, token audience, npm scope `@saas-template/`), `saas_template` (cookie and storage prefixes), `SaaS Template` (product name in all locales, emails, TOTP issuer). It skips this README, `docs/adr/0008-*`, `docs/runbooks/template-upstream.md` and itself. It is safe to re-run with the same arguments.

Then make it yours:

- Rewrite this README, `docs/design.md` (add your domains) and `CONTEXT.md` (add your terms).
- Landing copy: `frontend/shared/i18n/messages/landing/*.json` (all 6 locales). Legal placeholders (company, emails, law): `frontend/landing/src/lib/legal-config.ts`; legal texts need a lawyer (`frontend/landing/LEGAL_REVIEW.md`).
- Plans: `frontend/shared/plans/src/catalog.ts` is an example (limits `projects`, `integrations`, metered usage, history, AI credits, members). Rename to your dimensions in the catalog, `backend/shared/entities/src/entitlements.rs`, `billing` and the translations; `pnpm --filter @<slug>/plans export:catalog` keeps `catalog.json` in sync (`billing` tests check it).
- Add product features: `backend/features/<name>` (copy the `workspace` shape, `backend/CLAUDE.md`), one entry in `deployment/src/domains.ts`, app pages under `frontend/app/src/app/[locale]/(app)/` (`frontend/CLAUDE.md`).

## Local dev

Needs Rust 1.91+, Node 24 + pnpm, Docker (DynamoDB Local). Lambda builds: `cargo-lambda` + `zig`.

```sh
make db                # DynamoDB Local on :8000 (recreating it wipes local data)
make dev-auth          # auth API :8085 (login codes printed to the log)
make dev-workspace     # workspace API :8082
make dev-billing       # billing API :8083
make dev-admin         # admin API :8084
make fe-dev            # app http://localhost:3000 (dev auth, no backend needed)
make fe-dev-admin      # admin portal http://localhost:5173
make fe-dev-landing    # landing http://localhost:4321
make edge-dev          # Worker on :8787 in front of the local APIs
scripts/demo-stack.sh  # or: everything at once with real email-code sign-in (app :3100, admin :5174)
scripts/login-code.sh  # last emailed login code; scripts/totp-code.py <secret> for TOTP
make make-admin EMAIL=you@example.com   # admin role for the portal
```

## Test

```sh
make lint test               # backend: fmt, clippy -D warnings, layer check; all Rust tests
make test-dynamodb           # contract suites against DynamoDB Local (DYNAMODB_ENDPOINT, default :8000)
make fe-lint fe-test fe-e2e  # i18n + ESLint + types; Vitest; Playwright on the static builds
make edge-lint edge-test     # Worker (Miniflare)
make deploy-lint deploy-test # Pulumi program (mocks, no AWS)
```

CI runs all of them.

## Deploy

`deployment/README.md`: one-time AWS/Cloudflare/Paddle setup, stack config (`Pulumi.dev.yaml`, `Pulumi.prod.yaml`), secrets, then `make deploy STACK=dev` and `make smoke STACK=dev`. Runbooks: `docs/runbooks/` (auth keys and SES, Paddle, dead-letter queues).

## Template updates

The template keeps improving; products pull its fixes with a normal git merge from the `upstream` remote.

In a product started from the template (shared history):

```sh
git fetch upstream
git switch -c template-update
git merge upstream/main
scripts/init-project.sh <slug> "<Product Name>"   # renames identifiers the merge brought in
make lint test fe-lint fe-test                   # then commit and open a PR
```

Conflicts are expected where the product changed the same lines (for example lines with the renamed identifiers, landing copy, the Plan catalog): keep the product's version of product-specific content and take the template's fix for the rest.

In a product that existed before the template (no shared history), record the template once as a baseline without taking its files, so later template commits merge as normal diffs:

```sh
git remote add upstream <saas-template repo URL>
git fetch upstream
git merge -s ours --allow-unrelated-histories upstream/main -m "Merge saas-template upstream (baseline, ours)"
```

After that, `git merge upstream/main` brings in only the template commits made after the baseline.

Contributing back: make template fixes in this repo (generic code only, no product names), commit them on `main`, then merge into each product as above.
