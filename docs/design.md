# SaaS Template — Technical Design

The generic foundation every product built from this template shares. Glossary: [`/CONTEXT.md`](../CONTEXT.md). Decisions with trade-offs: [`docs/adr/`](adr/). A product adds its own sections (its domains, data, jobs) to this file.

## 1. Hard constraints

- Frontend: Next.js app (plus Vite React admin, Astro landing).
- Backend: Rust, serverless.
- **$0/month fixed cost.** Usage-based cost is fine (LLM, email, payment fees). Never trade user experience for cost.

## 2. Stack

| Concern | Choice |
|---|---|
| Compute | AWS Lambda, Rust, arm64, `provided.al2023`, built with `cargo-lambda` (ADR-0001) |
| HTTP | axum + `lambda_http`; runs as plain local server too |
| Exposure | Function URLs, `AWS_IAM` auth, behind a TypeScript Cloudflare Worker at `api.<domain>` signing SigV4 (ADR-0004). Worker IAM user: `lambda:InvokeFunctionUrl` (`lambda:FunctionUrlAuthType=AWS_IAM`) and `lambda:InvokeFunction` (`lambda:InvokedViaFunctionUrl=true`) on the routed functions only. No API Gateway. |
| DB | DynamoDB on-demand, single table, behind per-entity tables API (ADR-0002). TTL for retention. |
| Cross-domain events | SNS topic + filter policies → Lambda (ADR-0003). In-memory impl for local. |
| Schedules | EventBridge Scheduler → each domain Lambda (same binary handles HTTP, SNS, schedule events) |
| Secrets | SSM Parameter Store SecureString (standard tier, AWS-managed key), read at cold start, cached. No customer-managed KMS (costs $1/mo). |
| Credential encryption | AES-256-GCM envelope in app; AAD binds a value to its row and field (e.g. `workspace_id|<row id>|<field>`); `key_version` for rotation. Tokens never returned to frontend (last 4 chars only). |
| Auth | Own auth, built in Rust (ADR-0009), part of the template: passwordless email code (SES, hashed, 10-min expiry, attempt limits) verified **before** account creation; Google via OIDC (more providers later); own signed access token (key in SSM) + rotating refresh cookie, revocable; internal user ids with a Login Identity mapping; disposable-email blocklist. Two-Step Verification (TOTP + Recovery Codes, ticket 46). Admin = `role=admin` on our user **and** a two-step verified session (`amr` has `otp`). |
| Payments | Paddle only, MoR (ADR-0006) |
| Email | AWS SES for login codes and product emails |
| Frontend hosting | Cloudflare Pages (app, admin, landing). Vercel Hobby rejected: no commercial use. |
| Admin protection | Cloudflare Access (free ≤50 users) on the portal and the admin API paths, checked again by the edge Worker + our `role=admin` check with a two-step verified session + `admin` Lambda |
| IaC | Pulumi (TypeScript), local file state in `deployment/.pulumi-state/` (git-ignored, Dropbox-synced, no concurrent `up`), `passphrase` secrets provider (not `awskms`). Stacks: `dev`, `prod`, one AWS account. |
| Observability | `tracing` JSON logs → CloudWatch (14-day retention set by Pulumi), Sentry free tier (FE + BE), AWS Budgets alert at $1, free-tier usage view in admin |
| Analytics | GA4, PostHog Cloud, Microsoft Clarity, Google Search Console; consent banner with Google Consent Mode v2 (nothing runs before consent); all behind a frontend `analytics` package |
| CI | GitHub Actions |
| Domain | Decided later. Use `*.pages.dev` / `*.workers.dev` until then (Paddle approval, SES production access and Google OAuth need a real domain). |

## 3. Repository layout

```
backend/                          # one Cargo workspace; every module/feature is its own crate
  shared/
    entities/                     # entities shared across features (user.rs, ...)
    modules/                      # each = trait + impls in one crate, impls behind cargo features
      db/  event-bus/  secrets/  cipher/  auth/  notifier/  payments/
      i18n/ (Fluent)  runtime/  observability/  http/  clock/
      flags/  health/  audit/  env/  aws/
  features/<domain>/              # one crate + one binary = one Lambda
    presentation/  lambda_handler.rs  schemas.rs
    domain/        usecases/<usecase>.rs  entities/<private_entity>.rs  (+ repository traits)
    data/          repository_impl.rs
                   datasources/  db_datasource.rs  <service>_api_datasource.rs
frontend/                         # pnpm workspace
  shared/                         # ui, i18n catalogs, analytics + consent, config (eslint/tsconfig/tailwind)
  app/                            # Next.js, static export, next-intl
  admin/                          # Vite + React, react-i18next (en, vi)
  landing/                        # Astro: one page with sections + info pages
edge/                             # Cloudflare Worker proxy (TypeScript)
deployment/                       # Pulumi; builds each feature with cargo-lambda and zips `bootstrap`
docs/                             # design.md, adr/, runbooks/, agents/
scripts/                          # init-project.sh, demo-stack.sh, login-code.sh, totp-code.py
CONTEXT.md  CLAUDE.md (+ AGENTS.md symlink)
```

Dependency rule: `domain` depends on no infra crate. Enforced in CI.

## 4. Domains (one Lambda each)

| Lambda | Owns |
|---|---|
| `auth` | Users (internal ids), Login Identities, login codes, sessions and refresh tokens, Google OIDC, Two-Step Verification (TOTP, Recovery Codes), access token signing (ADR-0009) |
| `workspace` | Profiles (user record: email, language), Workspaces (currency, time zone, onboarding), Members |
| `billing` | Plans, Entitlements, trial, Paddle checkout and webhooks, Discount Codes, founding-member offer, admin Plan overrides |
| `admin` | Admin APIs: workspaces/users, feature flags, audit log, system health (Plan overrides and Discount Codes are served by `billing`) |

A product adds its own domains next to these (one crate in `backend/features/<name>`, one entry in `deployment/src/domains.ts`, routes in the edge Worker). Domains talk through the event bus (ADR-0003), never by importing each other's crates (exception: a feature's read model used as a library, see `backend/CLAUDE.md`).

## 5. Commerce

The Plan catalog (`frontend/shared/plans`, mirrored in `billing`) is an example to adapt:

| Plan | Monthly / Annual |
|---|---|
| Free | $0 |
| Starter | $19 / $190 |
| Pro (highlighted) | $49 / $490 |
| Agency | $149 incl. 10 projects, then +$9 each ($6 from the 51st) |
| Scale / Enterprise | "Contact us" |

- Example Entitlements: projects, integrations, metered usage (USD band), history days, AI credits per month, Members; feature ids in the catalog. Rename them to the product's own dimensions (catalog, `shared_entities::entitlements`, `billing`, translations).
- Regional pricing bands 0% / -30% / -50%. No monthly price under $15.
- Exceeding an Entitlement never blocks the product; it only shows an upgrade prompt.
- 14-day Pro trial, no card, drops to Free. Annual = 2 months free. Founding member: first 100 annual buyers 40% off for life.
- Discount Codes: created in admin via Paddle API; no public deals page.

## 6. Frontend

- i18n launch locales: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi`. RTL-ready layout (CSS logical properties) so `ar` is cheap next; then `tr`, `de`, `fr`. 
- Rule: every FE feature change ships all locales, professionally translated; glossary of never-translated terms; CI checks missing/extra keys; ESLint blocks literal UI strings.
- Landing (`frontend/landing/`, Astro): single page with sections (hero, problem, how it works, features, pricing, FAQ, CTA; placeholder copy) + info pages: About, Contact, Terms, Privacy, Refund, Cookies, DPA, Acceptable Use, Subprocessors. Legal texts are drafts, need lawyer review.
- Skills to install at FE milestones: `ui-ux-pro-max-skill` (github.com/nextlevelbuilder/ui-ux-pro-max-skill), `landing-page-design` (ui-skills.com/skills/elayadesign/landing-page-design).

## 7. Testing and local dev

- Domain: unit tests, test-first. Repositories: DynamoDB Local (Docker). Webhooks: signed fixtures (Paddle). FE: Vitest + Playwright smoke per locale.
- Local: `docker compose` (DynamoDB Local only), in-memory event bus, axum servers run directly, `make dev`.
