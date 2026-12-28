# WABA Watchdog — Agreed Technical Design (MVP)

Result of the design grilling session on 2026-12-26. Glossary: [`/CONTEXT.md`](../CONTEXT.md). Decisions with trade-offs: [`docs/adr/`](adr/). Research: [`docs/research/`](research/).

Scope note: the MVP includes **all** features in `IDEA_VI.md` (BRIEF.md was a subset).

## 1. Hard constraints

- Frontend: Next.js app (plus Vite React admin, Astro landing).
- Backend: Rust, serverless.
- **$0/month fixed cost.** Usage-based cost is fine (LLM, email, payment fees). Never trade user experience for cost.
- Product is **advisory only**: analyze, alert, suggest. Never act on the customer's systems.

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
| Credential encryption | AES-256-GCM envelope in app; AAD = `workspace_id|connection_id`; `key_version` for rotation. Tokens never returned to frontend (last 4 chars only). |
| Auth | Own auth, built in Rust (ADR-0009), part of the template: passwordless email code (SES, hashed, 10-min expiry, attempt limits) verified **before** account creation; Google via OIDC (more providers later); own signed access token (key in SSM) + rotating refresh cookie, revocable; internal user ids with a Login Identity mapping; disposable-email blocklist. Two-Step Verification (TOTP + Recovery Codes, ticket 46). Admin = `role=admin` on our user **and** a two-step verified session (`amr` has `otp`). |
| Payments | Paddle only, MoR (ADR-0006) |
| LLM | Rig used directly, OpenAI-compatible providers via config, cheap models by default (ADR-0007). Long agent runs = async job + stream/poll. Agent tools read-only, tenant-scoped. |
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
      flags/  health/  audit/  meta-graph/
  features/<domain>/              # one crate + one binary = one Lambda
    presentation/  lambda_handler.rs  schemas.rs
    domain/        usecases/<usecase>.rs  entities/<private_entity>.rs  (+ repository traits)
    data/          repository_impl.rs
                   datasources/  db_datasource.rs  cache_datasource.rs  meta_api_datasource.rs
frontend/                         # pnpm workspace
  shared/                         # ui, i18n catalogs, analytics + consent, config (eslint/tsconfig/tailwind)
  app/                            # Next.js, static export, next-intl
  admin/                          # Vite + React, react-i18next (en, vi)
  landing/                        # Astro: one page with sections + info pages
edge/                             # Cloudflare Worker proxy (TypeScript)
deployment/                       # Pulumi; builds each feature with cargo-lambda and zips `bootstrap`
docs/                             # design.md, adr/, research/, runbooks/
CONTEXT.md  CLAUDE.md (+ AGENTS.md symlink)
```

Dependency rule: `domain` depends on no infra crate. Enforced in CI.

## 4. Domains (one Lambda each)

| Lambda | Owns |
|---|---|
| `ingest` | Data acquisition for every Data Mode. Meta webhook GET verify / POST (no user auth; verify HMAC on raw body, dedupe, store raw, publish to bus). Meta App Connections (encrypted credentials, Data Mode), WABA claims, discovered WABAs / Phone Numbers, `/connections` (owner auth). Runs the Template poll and publishes what Meta returns as Observations; stores no Template state. Owns Phone Number Quality Rating state (ticket 27, section 5). Product part, so `workspace` stays generic (ADR-0008). |
| `auth` | Users (internal ids), Login Identities, login codes, sessions and refresh tokens, Google OIDC, Two-Step Verification (TOTP, Recovery Codes), access token signing (ADR-0009) |
| `workspace` | Profiles (user record: email, language), Workspaces, Members, settings (default Workspace Currency from `workspace.currency_suggested`), onboarding |
| `templates` | Template state + snapshots, Category history, Reclassification detection, Lint (rules + LLM), Appeal Pack |
| `spend` | Message billing state, Rate Card, FX, Estimated vs Meta-Reported Spend, Budgets, BSP Reconciliation, Frequency-Cap Failure counts |
| `alerts` | Alert rules, Channels, outbox delivery, Action Webhooks, Playbooks, history |
| `billing` | Plans, Entitlements, trial, Paddle webhooks, Discount Codes |
| `admin` | Admin APIs: workspaces/users, plans and overrides, rate card upload, lint rules, alert defaults, playbook content, feature flags, system health |

Template (generic) part: `auth`, `workspace`, `billing`, `admin`, all shared modules except `meta-graph`. Product part: `ingest`, `templates`, `spend`, `alerts`, `meta-graph`, rate card.

## 5. Data acquisition (ADR-0005)

All three Data Modes are built:

- **Polling** (base, works for BSP users): user's own system user token, `whatsapp_business_management` only. Templates daily (every 6h in last 5 days of month), phone quality hourly, `pricing_analytics` every 30 min. Well under Meta's 200 calls/h per app per WABA.
- **Webhook** (direct Cloud API users): URL `/webhooks/meta/{connection_id}`; per-connection verify token stored hashed; subscribe `messages`, `template_category_update`, `phone_number_quality_update`, `message_template_quality_update`. Must live-test whether BSP-sent message statuses reach a second app.
- **Tech Provider**: Meta one-click signup (Embedded Signup) with the product's own Meta app (ticket 41, flag `tech_provider`, runbook `docs/runbooks/meta-tech-provider.md`). The app sends the signup code + WABA id to `POST /connections/tech-provider`; `ingest` exchanges the code for a business token (sealed, never returned), claims and discovers the WABA, subscribes our app. Webhooks of our app arrive on one URL `/webhooks/meta/tech-provider` (our App Secret) and are routed to the connection holding each `entry[].id` WABA's claim. Start Meta business verification early; roll out after Meta's H1 2027 changes.

Idempotency and avoiding redundant fetches:
- Every input becomes an **Observation** with a natural key. Examples: message status `(wamid, status)`; template change `(template_id, category, correct_category)`; whole payload `sha256(body)`.
- Publish-then-mark: a dedupe marker (Observation key, whole payload) is written only after the publish succeeded. A crash before the mark means the retry publishes again, never that a fact is lost. Delivery is **at-least-once**: every envelope carries a stable event id (sha256 of Workspace + natural key) and **consumers dedupe by event id**.
- **Coverage Watermark** per (WABA, data kind): pollers skip what a webhook already delivered.
- **Safety Poll** always runs daily, even with healthy webhooks.
- Billing per `wamid`: keep `pricing` from any status; bill once on first `delivered`/`read`; never bill `sent → failed`. Handle new `pricing.type`/`subtype` values (post 2026-10-01); `billable` is being deprecated.
- IDs (`message_template_id`, `wamid`, phone ids) stored and sent to JS as strings.
- `wamid` is pseudonymized in `ingest` before anything is stored or published (it is base64 that often embeds the recipient's number): `statuses[].id` and `messages[].id` become a keyed HMAC per Workspace under `phone_hash_key` (domain-separated from the Recipient Hash). Stable, so `(wamid, status)` dedupe and per-`wamid` billing work on the pseudonym; `context` ids are dropped.
- `template_category_update` variants: impending (`correct_category`) and applied (`previous_category`, sometimes missing → diff against stored state).

Template state ownership (ticket 22):
- `ingest` holds the credentials, so it polls: schedules `poll-templates` (daily 03:00 UTC) and `poll-templates-month-end` (every 6h on days 24-31; runs only in the last 5 days of the month). It loops WABAs through the `all_wabas` index (no scans), reads `message_templates` and publishes `observation.template_state` per Template (status, Category, `correct_category`, `previous_category`, components, content sha256). A new connection publishes its Templates at once. Flag `template_monitoring` (default on) gates both sides.
- `templates` owns Template state (`template_state`, sparse index `flagged_templates`), revisions with content snapshots (`template_revision`) and first-writer-wins category Observations keyed `(template_id, category, correct_category)` (`template_observation`). It diffs the Observation against stored state: Impending (`correct_category` set and different), Applied (Category changed; `previous_category` or else the stored Category), and publishes `reclassification.detected` (`shared_entities::reclassification`, event id `reclassification:{ws}:{template}:{revision}:{kind}`) before saving, for `alerts` (ticket 23).
- Category webhooks (ticket 24): `templates` also consumes `observation.template_category_update` and maps it to the same reading (impending: current Category + `correct_category`; applied: new Category + `previous_category`; no status/content). One detection for both sources: whichever arrives first makes the revision and the signal, the other finds nothing new.
- Coverage Watermark (ticket 24, `ingest`, table `coverage_watermark`, one row per (WABA, kind, writer `push|poll`)): watermark = later of the push arrival and the last poll (source), plus Meta's last pushed event time. `poll-templates` is the Safety Poll (never skipped). `poll-templates-month-end` is routine: it skips a WABA only when its Data Mode receives push, Meta already pushed `template_category` for it once, push health is `healthy` with no failed subscription, and the watermark is <= 26 h old. Otherwise it polls.
- Why not `templates` polling Meta: it would need `ingest` tables and the token cipher keys (least privilege).

Quality Rating ownership (ticket 27; earlier plan: `spend`):
- `ingest` owns the current Quality Rating per Phone Number, on the Phone Number row (`waba_phone_number`: raw `quality_rating`, last known rating, revision, checked/changed times). Reason: it holds the token, already stores the discovered Phone Numbers, and only it can re-read Meta when a webhook arrives. `spend` keeps money only.
- Poll: one schedule `poll-quality` (hourly). The 04:00 UTC run is the daily Safety Poll; the other runs are routine and use the Coverage Watermark (kind `phone_quality`) with the same skip rule as Templates.
- Webhook: `phone_number_quality_update` becomes `observation.phone_quality_update` (natural key, first writer wins). Meta's payload has no rating (only `event` `FLAGGED`/`UNFLAGGED`/`DOWNGRADE`/`UPGRADE`/..., limits, and the display number), so `ingest` subscribes to its own Observation and re-reads that WABA's Phone Numbers at once.
- Rules (`domain/entities/phone_quality.rs`): RED < YELLOW < GREEN; `UNKNOWN` is stored but never ranked (last known rating kept). Lower = downgrade, higher = recovery. First assessment of a number already below GREEN = `first_seen` downgrade (shown in the app, not delivered). Each stored change gets the next revision; `phone_quality.changed` (`shared_entities::phone_quality`, event id `phone_quality:{ws}:{phone}:{revision}`) is published before the conditional save (version check: poll vs push refresh, first writer wins, the loser re-reads and finds nothing new).
- `alerts`: Alert type `quality_downgrade`, one active per Phone Number. Same rating again joins; a further drop supersedes and keeps where the drop started; a recovery back to that rating (GREEN if unknown) resolves it with reason `recovered`; a partial recovery keeps it open. Severity: RED critical, YELLOW warning. Flag `quality_monitoring` (default on) gates poll, refresh and Alerts.
- Not done: messaging limit tier alerts (the webhook's `DOWNGRADE` event and limits are kept in the Observation only).

Retention (DynamoDB TTL): raw payloads 30d; dedupe keys 7d; per-`wamid` billing state 35d; category history, template snapshots, alerts, daily spend counters kept.

## 6. Money

- Rate Card: versioned CSV in repo from Meta's card, country → Market map, loaded at deploy; editable/uploadable in admin. List rates only (volume tiers ignored, UI says "estimate at list rate"). Unknown country/category → counted as "unpriced", never guessed.
- Country from `recipient_id` via the `phonenumber` crate, in `ingest` before anything is stored or published: the number is replaced by `recipient_country` (unknown → none, never guessed) and a Recipient Hash (keyed HMAC per Workspace, secret `phone_hash_key`, `docs/runbooks/phone-hash-key.md`). No end-user phone number is stored.
- Service messages: 1,000 free per calendar month per phone number, then Utility rate.
- **Workspace Currency**: default = WABA's Meta currency, user can change. Meta amounts stored in their original currency; convert with daily ECB rates (frankfurter.app) only when currencies differ.
- **Budget day** = Workspace local date (timezone chosen at onboarding, preselected from the browser if known, else UTC; change affects future only). Counters keyed by local date at write time.
- With webhook: Estimated Spend real-time, `pricing_analytics` daily reconcile ("estimate vs Meta" accuracy shown). Without: `pricing_analytics` volume × Rate Card (Meta hides COST on BSP credit lines).
- BSP Reconciliation: user uploads BSP invoice (CSV or form); compare to Meta-Reported Spend + Rate Card; FE guides every manual step.

## 7. Alerts

- Default rules (editable per Workspace): Reclassification (impending or applied, or `correct_category` ≠ `category`) → immediate; Frequency-Cap Failure ≥20 per WABA in 15 min, 1h cooldown; any Quality Rating downgrade; Budget at 80% and 100%, once per day each.
- States: open → acknowledged → resolved (auto-resolve where possible).
- Every Alert type has a Playbook (what happened / why / next steps + deep links), content managed in admin, translated.
- Channels: Slack, Discord, Telegram, email (SES), Action Webhook (HMAC-signed, `suggested_action`, advisory only).
- Alerts page lists all alerts with next action per alert.
- Alert/email/Slack texts are localized (Fluent); locale per user, override per Channel.

## 8. Templates features

- **Lint**: rule-based (phrase lists, discount/CTA patterns, emoji/URL heuristics, variable sample checks) + LLM review; rules in DB, edited in admin; languages = UI languages.
- **Appeal Pack**: no Meta API for appeals. Backend stores template snapshot at every change + triggering Observations + delivery stats; frontend renders printable report (browser "Save as PDF") + CSV/JSON; LLM-drafted appeal text; step guide for WhatsApp Manager; 60-day countdown.
- `template_analytics` needs a permanent opt-in on the WABA → explicit consent in onboarding; features work without it.

## 9. Commerce

Plans v1 (see `research/pricing-strategy.md`):

| Plan | Monthly / Annual |
|---|---|
| Free | $0 — 1 WABA, 1 number, ≤$300 spend, Reclassification + quality alerts |
| Starter | $19 / $190 |
| Pro (highlighted) | $49 / $490 |
| Agency | $149 incl. 10 WABAs, then +$9 each ($6 from 51st) |
| Scale / Enterprise | "Contact us" until demand |

- Regional pricing 0% / -30% / -50% by monitored phone numbers' country codes. No monthly price under $15.
- Exceeding an Entitlement never stops monitoring; prompt upgrade only.
- 14-day Pro trial, no card, drops to Free. Annual = 2 months free. Founding member: first 100 annual buyers 40% off for life. No lifetime deal.
- Discount Codes: created in admin via Paddle API; no public deals page.

## 10. Frontend

- i18n launch locales: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi`. RTL-ready layout (CSS logical properties) so `ar` is cheap next; then `tr`, `de`, `fr`. See `research/i18n-languages.md`.
- Rule: every FE feature change ships all locales, professionally translated; glossary of never-translated terms; CI checks missing/extra keys; ESLint blocks literal UI strings.
- Landing (`frontend/landing/`, Astro): single page with sections (problem, proof, how it works, features, pricing + ROI calculator, FAQ, CTA) + info pages: About, Contact, Terms (incl. advisory-only clause), Privacy, Refund, Cookies, DPA, Acceptable Use, Subprocessors. Copy written for end users (not taken from IDEA). Legal texts are drafts, need lawyer review.
- Skills to install at FE milestones: `ui-ux-pro-max-skill` (github.com/nextlevelbuilder/ui-ux-pro-max-skill), `landing-page-design` (ui-skills.com/skills/elayadesign/landing-page-design).

## 11. Testing and local dev

- Domain: unit tests, test-first. Repositories: DynamoDB Local (Docker). Webhooks: signed fixture replay (duplicates, out-of-order). FE: Vitest + Playwright smoke per locale.
- Local: `docker compose` (DynamoDB Local only), in-memory event bus, axum servers run directly, cloudflared tunnel for Meta webhooks, `make dev`.

## 12. Build sequence

Tasks will be produced later by to-spec / to-tickets. Agreed order:

F0 skeleton, rules, docs, CI, local dev → F1 shared modules → **P1 `ingest` webhook** (early validation; stays out of template) → F2 `workspace` + own auth + app/admin shells + frontend shared → F3 `billing` + Paddle + discounts + entitlements → F4 landing + legal + analytics + consent → F5 deployment (Pulumi, Worker, Pages, budgets) → **extract `saas-template`** (ADR-0008) → P2 Meta Graph + polling + watermark + safety poll → P3 spend engine → P4 templates (reclassification, Lint, Appeal Pack) → P5 alerts + Playbooks + Channels → P6 Tech Provider mode → P7 hardening + launch.

## 13. Open items to verify (spikes / live tests)

- BSP-sent message statuses reach a second subscribed app? (P1/P2 live test)
- Ownership of BSP Messaging Account under Meta's new model; client system user token access.
- `pricing_analytics` data latency.
- Paddle: Vietnam payout method and wire fees (contact vendor); Vietnam tax threshold (accountant).
- Rig: pinned version builds on Lambda arm64; structured output + tool loop with chosen cheap model via OpenAI-compatible API.
- Cheap model choice ("Gemini Neon" mentioned — confirm exact model name).
