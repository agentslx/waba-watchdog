# 18 — Frontend hosting, admin protection, Sentry and prod stack

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** App, admin and landing are deployed to Cloudflare Pages and talk to the backend through the Worker; the admin portal sits behind Cloudflare Access; frontend and backend errors reach Sentry; a prod stack exists next to dev.

**Blocked by:** 17, 08, 14

**Status:** ready-for-human (first real deploy: Cloudflare Zero Trust + Pages token, Sentry projects)

- [x] Pulumi manages Pages projects, Access policy for admin, Worker routes
- [x] Sentry wired in app, admin, landing and Lambdas
- [ ] prod stack deploys with the same command
- [ ] Runs on free subdomains until a domain is bought

## Comments

> **Superseded in parts (2026-12-27, code review SP-09).** The comment below is history; where it differs, this note wins.
> - Auth is our own (ticket 43, ADR-0009), not Clerk. Prod config keys: `authIssuer`, `authAudience`, `authCookieSameSite`, `sesFromAddress`, `sesCreateIdentity` (dev owns the SES identity), secrets `authSigningKey`, `authVerificationKeys`, `authCodeKey` (`make auth-keygen`). There is no `clerkIssuer`/`clerkAuthorizedParties`. `internal_api_token` / `internalApiToken` was removed with the internal billing route (ticket 09 note).
> - The admin API **is** behind Cloudflare Access: app `admin-api-access` on the API host paths `/admin` and `/billing/admin/` (`deployment/src/pages.ts`), and the edge Worker verifies the Access JWT again (`edge/README.md`). App and landing are public.
> - `corsAllowedOrigins` is optional now: the app and admin Pages origins are added to the edge CORS list and to `auth` `AUTH_ALLOWED_ORIGINS` automatically; leave localhost out of deployed stacks.
> - Current human steps: `deployment/README.md` (first deploy, config table) and `docs/runbooks/auth.md`.

**Done (agent), not deployed.** Two boxes open: nothing ran against real AWS / Cloudflare / Sentry (no credentials). `pulumi preview` on a throwaway local stack with fake credentials: 45 resources, no errors (8 Cloudflare: 3 Pages projects, OTP login, Access policy + app, Worker, workers.dev). Docs: `deployment/README.md` (section "Deploy order").

What exists:
- **Domain list** (`deployment/src/domains.ts`): `billing` (publishes `entitlements.changed`; subscribes `workspace.created` + DLQ; schedule `end-expired-trials` `rate(1 hour)`; secret `internal_api_token`; env auth + `WORKSPACE_API_URL` = API URL; route `/billing`; smoke `GET /billing` -> 401) and `admin` (table `read`, auth env, route `/admin`, smoke `GET /admin/me` -> 401). `workspace` now `publishes: true` (it publishes `workspace.created`). Shared `authEnv(ctx)` for the 3 user-facing domains (ticket 43 replaces it). `edge/wrangler.jsonc` routes `/billing` (8083) and `/admin` (8084), CORS + `:5173`. New secret `internal_api_token` is **required** (config `internalApiToken`): the optional-secret placeholder `"unset"` would have been a valid token.
- **Billing fix**: `GET /billing` forwarded only `Authorization` to the workspace API; behind the edge that is the SigV4 header. It now reads `X-Client-Authorization` first (Seam-1 test added).
- **Pages** (`deployment/src/pages.ts`): 3 `PagesProject`s, direct upload (no Git source, no Cloudflare builds; the free 500 builds/month are not used). Names `waba-watchdog-<stack>-app|-admin`, `waba-watchdog-<stack>`; prod `waba-watchdog-app|-admin`, `waba-watchdog` (= the defaults hard-coded in the frontends); `pagesProjectNames` overrides. URLs come from `project.subdomain` (Cloudflare may suffix a taken name). Content: `scripts/deploy-pages.ts` (`make deploy-pages [ONLY=app]`, run by `make deploy`) builds each site with the stack output `pages.sites.<site>.env`, drops inherited `NEXT_PUBLIC_*`/`VITE_*`/`PUBLIC_*` from the shell, checks `index.html`, `wrangler pages deploy --branch main` (wrangler from `edge/`).
- **Build env** (`pagesBuildEnv`): app `NEXT_PUBLIC_APP_ENV/API_URL/SITE_URL`, analytics ids, Sentry; admin `VITE_APP_ENV/API_URL`, Sentry; landing `PUBLIC_SITE_URL/APP_URL`, analytics ids, `GOOGLE_SITE_VERIFICATION`, Sentry; plus `appBuildEnv`/`adminBuildEnv`/`landingBuildEnv` config objects for anything else (the auth client key; I did not touch auth). API URL = `https://<edgeHostname>` or `https://waba-watchdog-<stack>-edge.<cloudflareWorkersSubdomain>.workers.dev` (or `apiUrl`), computed from config so Lambda env does not depend on the Worker (no cycle). The Worker CORS list = `corsAllowedOrigins` + the app and admin Pages origins.
- **Access**: self-hosted app on `<admin>.pages.dev` and `*.<admin>.pages.dev` (previews), one allow policy with `adminEmails` (lowercased, deduplicated, validated), 24 h session, HttpOnly + SameSite=Lax cookie. One-time PIN login created by the stack with `accessCreateOtpLogin: true` (dev; one per account), then `allowedIdps` + auto-redirect. App, landing and the admin API are not behind Access (the API is called cross-origin; the `admin` Lambda checks `role=admin`). *(Superseded: the admin API paths are behind Access now, see the note at the top of Comments.)*
- **Sentry backend** (`infra-observability`, `sentry` 0.49 without default features: backtrace, contexts, panic, reqwest + rustls, tracing; no release-health/logs/metrics): `init()` now returns a guard (`let _observability = ...` in all 4 `main.rs`). `SENTRY_DSN` unset/invalid = off. `ErrorLayer` (ERROR -> event) + `BreadcrumbLayer` (WARN/INFO), no span layer. `before_send`/`before_breadcrumb` = `scrub`: emails, bearer/JWT/Meta `EAA...` tokens, `+` phones and bare 11-15 digit runs (`wa_id`), URL queries; sensitive keys (token, secret, password, authorization, cookie, email, phone, signature, ...) -> `[Filtered]`; request body/query/cookies/env dropped; user = id only. 10-digit Unix seconds and 16+ digit Meta ids are kept. Pulumi sets `SENTRY_DSN`, `SENTRY_ENVIRONMENT` (= `APP_ENV`), `SENTRY_RELEASE` (`waba-watchdog@<git sha>`, same for frontends) on every Lambda when `sentryDsnBackend` is set. Tests: `shared/modules/observability/tests/sentry.rs` (7).
- **Sentry frontend**: new `@waba/monitoring` (`frontend/shared/monitoring`): `startMonitoring(env)` lazy-imports `@sentry/browser` 11 only when a valid DSN is set; `dataCollection` off for user info, cookies, headers, bodies, query params; `BrowserSession` integration removed; no replay, no tracing; same scrub rules in `scrub.ts` (9 tests). Wired: app `components/monitoring.tsx` in the locale layout, admin `main.tsx`, landing `Layout.astro` script. `captureError()` is exported for error boundaries (none wired yet).
- **Stacks**: `Pulumi.prod.yaml` next to dev with the new keys (commented), `accessCreateOtpLogin: false`. Same command: `make deploy STACK=prod`.
- **Tests**: deployment 31 (new `test/pages.test.ts`: projects exist and are direct-upload, real subdomain used, Access only on admin + previews, emails policy, OTP, bad email list refused, only free-plan resource types, build env, API URL, CORS merge; backend: Sentry env, billing/admin wiring, internal token required). `make lint`, `make test`, `make fe-lint`, `make fe-test`, `make edge-test`, `make deploy-lint` green.

For the Privacy Policy (ticket 14 / lawyer review):
- Sentry (Functional Software, Inc.) is a processor for error reports from app, admin, landing and the backend, on **legitimate interest** (security and reliability), not consent; it sets no cookies or local storage, so it is not in the Cookie Policy or the consent banner. Data: error message and stack trace, page URL without query, browser/OS, release, environment, opaque user id (app), IP address as seen by Sentry (turn on "Prevent Storing of IP Addresses" in the Sentry project settings, and the default server-side data scrubbers). Pick the EU data region (`*.ingest.de.sentry.io`) when creating the org. Retention per Sentry plan (free: 30 days).
- Cloudflare Access (admin only) processes operator emails for login codes; not customer data.

Human steps:
1. Cloudflare: activate Zero Trust (free plan, team name); API token with Workers Scripts, Pages, Access Apps/Policies and Access Organizations/IdP edit; `export CLOUDFLARE_API_TOKEN=...`.
2. *(Superseded: use the own-auth keys from the note at the top of Comments; no `internalApiToken`, no `clerk*`.)* ~~Per stack: `pulumi config set cloudflareAccountId`, `cloudflareWorkersSubdomain`, `adminEmails`, `--secret internalApiToken "$(openssl rand -hex 32)"`; prod also `clerkIssuer`/`clerkAuthorizedParties`/`corsAllowedOrigins` (auth values change with ticket 43).~~ Now: `cloudflareAccountId`, `cloudflareWorkersSubdomain`, `adminEmails`, `authIssuer`, `sesFromAddress`, the auth key secrets, `budgetEmail` (dev), as in `deployment/README.md`. If dev already has a one-time PIN login in the account (Zero Trust onboarding can create one), set `accessCreateOtpLogin false` for dev too.
3. Sentry: create the org (EU region), 4 projects (rust, nextjs/browser, react, astro/browser), set `sentryDsn*`; enable IP scrubbing.
4. `make fe-install edge-install deploy-install`, then `make deploy STACK=dev`, `make smoke STACK=dev`; open the admin URL (Access code mail), app and landing; throw a test error to check Sentry. Then the same with `STACK=prod`, and tick the last two boxes.

Open:
- Lambda freeze: Sentry sends from a background thread; an event raised right before the response may wait until the next invocation (or be lost on shutdown). If events go missing, flush (`sentry::Hub::current().client()...flush`) at the end of each invocation in `infra-runtime`.
- `/billing` prefix also exposes `/billing/internal/...` through the edge (token-guarded, 401 without it). If unwanted, add an edge deny list.
- Custom domains (Pages `PagesDomain`, Access destination on `admin.<domain>`, shared consent cookie from ticket 15) once a domain is bought.
- Release = git sha of HEAD, also with uncommitted changes.
- Sentry source maps are not uploaded (stack traces are minified); add `@sentry/cli` upload in `deploy-pages.ts` if needed (needs a Sentry auth token, which must stay out of the build env).
