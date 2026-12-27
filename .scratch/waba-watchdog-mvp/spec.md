# Spec: WABA Watchdog MVP

Status: ready-for-agent

References: design `docs/design.md`, glossary `CONTEXT.md`, decisions `docs/adr/0001`–`0008`, research `docs/research/*`.

## Problem Statement

Businesses and agencies sending WhatsApp messages through the Meta Cloud API (directly or through a BSP) get silently hurt by Meta. Meta's AI reclassifies approved Utility Templates to Marketing, which makes each message 2.5–9x more expensive and makes messages hit the per-user marketing cap (Frequency-Cap Failures, error 131049). Since 2026-10-01, Utility messages are billed even inside the 24h service window, and Service messages are billed after 1,000 per month per Phone Number. Phone Number Quality Ratings drop without warning. The sending dashboards still say "success". Teams find out only when the monthly bill arrives, or when customers complain that order notifications never came. Today they check WhatsApp Manager by hand, guess Template wording with ChatGPT, and cannot tell whether their BSP marks up Meta's prices. No independent tool watches all of this and warns them in time.

## Solution

WABA Watchdog is an independent, BSP-agnostic watchdog. A Workspace connects its WABAs in one of three Data Modes:
- **Polling**: we read Graph API with the user's own system user token. This works for BSP users.
- **Webhook**: Meta pushes events to us, in real time.
- **Tech Provider**: one-click connect through Meta's signup.

We turn every input into deduplicated Observations and only fetch what we don't already have. A daily Safety Poll still always runs.

On that data, the product:
- detects Impending and Applied Reclassifications
- calculates Estimated Spend against Meta's Rate Card, in the Workspace Currency
- compares Estimated Spend with Meta-Reported Spend
- tracks Frequency-Cap Failures, Quality Rating drops and daily Budgets
- raises Alerts to Slack, Discord, Telegram, email, or an advisory Action Webhook

Each Alert has a Playbook that tells the user what to do next. Users can Lint Template drafts before submitting them (rules + LLM), export an Appeal Pack within Meta's 60-day window, and run a BSP Reconciliation of their BSP invoice against Meta's prices.

The product is **advisory only**: it analyzes, alerts and suggests, and never acts on the customer's systems.

Around the product:
- a public landing site in 6 languages, with legal pages
- sign-up with verified email
- Plans billed through Paddle, with a trial and Discount Codes
- an admin portal for the operator

The generic foundation (shared modules, workspace, billing, admin, frontend shells, landing, legal, analytics, deployment) is built so it can be extracted into a reusable SaaS template.

## User Stories

### Visitor and marketing

1. As a visitor, I want a single-page landing site that explains the reclassification problem in plain words, so that I quickly understand if this product is for me.
2. As a visitor, I want to see how the product works in a few steps, so that I trust it is easy to set up.
3. As a visitor, I want an ROI calculator (my monthly volume × the Utility/Marketing price gap for my country), so that I see how much money is at risk.
4. As a visitor, I want a pricing section with a monthly/annual toggle and a highlighted recommended Plan, so that I can pick a Plan fast.
5. As a visitor from India, Brazil, Indonesia or other discounted regions, I want regional prices, so that the product is affordable for me.
6. As a visitor, I want the site in English, Latin American Spanish, Brazilian Portuguese, Indonesian, Simplified Chinese or Vietnamese, so that I can read it in my language.
7. As a visitor, I want an FAQ, so that common doubts (tokens, security, BSP compatibility, advisory-only) are answered.
8. As a visitor, I want Terms, Privacy, Refund, Cookie, DPA, Acceptable Use, Subprocessors, About and Contact pages, so that I can trust and legally use the service.
9. As a visitor in the EU, I want a cookie consent banner, with no analytics before I consent, so that my privacy choice is respected.
10. As a visitor, I want the site to load fast and work on mobile, so that I don't leave before reading.

### Sign-up and Workspace

11. As a new user, I want to sign up with email, and have my email verified with a code before my account exists, so that fake accounts are blocked.
12. As a new user using a disposable email domain, I want a clear message that it is not accepted, so that I know to use a real address.
13. As a user, I want to sign in with Google (when enabled), so that login is fast.
14. As a new user, I want a Workspace created for me at first login, with me as owner, so that I can start right away.
15. As an owner, I want to set my Workspace timezone at onboarding (preselected from my browser, else UTC; my language preselected from the UI locale), so that daily Budgets follow my business day.
16. As an owner, I want to set the Workspace Currency (default: my WABA's Meta currency), so that all money is shown in a currency I understand.
17. As a user, I want to choose my UI language, saved in my profile, so that the app and my Alerts use it.
18. As an agency owner, I want the Workspace model to support more Members later, so that my team can join without migration pain.

### Connecting WABAs

19. As an owner, I want an onboarding wizard that helps me pick a Data Mode (Polling, Webhook, Tech Provider) based on whether I use a BSP, so that I don't need to understand Meta internals.
20. As a BSP user, I want step-by-step guidance (with screenshots) to create a system user token with only the `whatsapp_business_management` scope in my own Meta Business account, so that I can connect read-only.
21. As a direct Cloud API user, I want to add a Meta App Connection (app id, app secret, system user token) and get my own webhook URL and verify token, so that Meta can push events to the product.
22. As a user, I want the product to subscribe my app to the WABA for me when my token allows it, so that I skip a manual Graph API step.
23. As a user, I want my token and app secret stored encrypted and never shown again (only the last 4 characters), so that my credentials are safe.
24. As a user, I want the product to check that my token can read the WABA before saving, so that I find mistakes immediately.
25. As a user, I want to be told if a WABA is already connected to another Workspace, so that duplicate monitoring and squatting are prevented.
26. As a user, I want WABAs, Phone Numbers and Templates under a Meta App Connection to be discovered automatically, so that I don't enter them by hand.
27. As a user, I want to be asked explicitly before the product enables Meta's per-template analytics opt-in, so that I control a permanent change on my WABA.
28. As a user, I want to connect through Tech Provider one-click signup when it is available, so that setup takes seconds.
29. As a user, I want to see each WABA's Data Mode and connection health (last data received, last poll, errors), so that I know monitoring works.
30. As a user, I want to rotate or remove a Meta App Connection, so that I can react if a token leaks.

### Data acquisition (system behavior seen by users)

31. As a user, I want Templates, Categories and `correct_category` checked daily, and every 6 hours in the last 5 days of the month, so that monthly reclassifications are caught early.
32. As a user, I want Quality Ratings checked hourly, plus real-time webhook updates when I'm in Webhook mode, so that drops are caught fast.
33. As a polling-only user, I want message volume from Meta's analytics every 30 minutes, so that my spend is tracked without a webhook.
34. As a user, I want the same fact received twice (webhook retry, poll + webhook) to count once, so that my numbers are correct.
35. As a user, I want the product to avoid fetching data a webhook already delivered, so that Meta rate limits are not wasted.
36. As a user, I want a daily Safety Poll even when webhooks are healthy, so that a webhook Meta failed to deliver never hides a Reclassification.
37. As a user, I want message statuses handled correctly even when they arrive out of order or duplicated, so that spend is right.

### Reclassification

38. As a user, I want an Alert as soon as Meta announces an Impending Reclassification (24h warning), so that I can act before the price changes.
39. As a user, I want an Alert when a Template's `correct_category` differs from its current Category, so that I see the upcoming monthly change.
40. As a user, I want an Alert when a Reclassification is Applied, even if Meta omits the previous Category, so that I'm never surprised.
41. As a user, I want a flagged-templates view listing all Templates at risk or already reclassified, with their current and upcoming Category, so that I can prioritize.
42. As a user, I want a Category history per Template, with content snapshots at each change, so that I know what changed and when.
43. As a user, I want to see the cost impact of a Reclassification (Template volume × price gap), so that I know how urgent it is.

### Spend

44. As a user, I want real-time Estimated Spend from my message statuses priced with Meta's Rate Card, so that I see costs before the invoice.
45. As a user, I want spend broken down by day, WABA, Phone Number, Template, Market and Category, so that I find what drives cost.
46. As a user, I want free Service messages (1,000 per month per Phone Number) and Utility-rate billing after that applied correctly, so that estimates follow Meta's rules.
47. As a user, I want messages from unknown countries or categories shown as "unpriced" rather than guessed, so that I can trust the numbers.
48. As a user, I want estimates labelled "estimate at list rate", so that I understand volume tiers are not applied.
49. As a user, I want Estimated Spend compared with Meta-Reported Spend daily, with the accuracy shown, so that I can trust the estimate.
50. As a user, I want all amounts converted into my Workspace Currency with daily FX rates, so that everything is comparable.
51. As a user, I want to set a daily Budget per Workspace or per WABA, so that I'm warned before overspending.
52. As a user, I want Budget Alerts at 80% and 100%, once per day each, so that I'm warned without spam.

### Delivery and quality

53. As a user, I want an Alert when Frequency-Cap Failures spike (default ≥20 per WABA in 15 minutes, 1-hour cooldown), so that I know my messages are blocked as marketing.
54. As a user, I want an Alert on any Quality Rating downgrade (GREEN→YELLOW, YELLOW→RED), so that I can fix it before my sending limits drop.
55. As a user, I want quality Alerts to resolve by themselves when the rating recovers, so that my list stays clean.

### Alerts, Channels and Playbooks

56. As a user, I want to add Slack, Discord and Telegram Channels and email recipients, so that Alerts reach my team where they work.
57. As a user, I want to add an Action Webhook with a signing secret, so that my n8n/Make automation receives a signed, advisory message (with a suggested action such as "pause") and decides itself.
58. As a user, I want the Action Webhook clearly labelled advisory only, so that I understand the product never stops my sending.
59. As a user, I want ready-made n8n and Make recipes for the Action Webhook, so that wiring it up is easy.
60. As a user, I want to choose which Alert types go to which Channel, so that routing fits my team.
61. As a user, I want to edit the default rule thresholds per Workspace, so that Alerts fit my volume.
62. As a user, I want an Alerts page listing all Alerts with state (open, acknowledged, resolved), filters and history, so that nothing is lost.
63. As a user, I want each Alert to show its Playbook (what happened, why it matters, next steps) with deep links (template detail, Lint, Appeal Pack), so that I know exactly what to do.
64. As a user, I want to acknowledge and resolve Alerts, so that my team knows who handled what.
65. As a user, I want Alert texts in my language, with a per-Channel language override, so that a shared English Slack channel still works.
66. As a user, I want a failed Channel delivery retried and shown as failed if it keeps failing, so that I know an Alert may not have reached me.

### Lint

67. As a user, I want to paste or pick a Template draft (with variable samples) and get a Lint, so that I find marketing-sounding wording before submitting it to Meta.
68. As a user, I want each Lint finding to highlight the exact phrase, explain why, and suggest a Utility-safe rewrite, so that I can fix it quickly.
69. As a user, I want Lint to work in English, Spanish, Portuguese, Indonesian, Chinese and Vietnamese, so that my local Templates are covered.
70. As a user, I want an LLM review on top of the rules, run by the product with no API key needed from me, so that I get smarter suggestions.
71. As a user, I want to see my remaining monthly Lint Entitlement, so that I know when I'd need to upgrade.

### Appeal Pack

72. As a user, I want an Appeal Pack for any Reclassification: timeline, Template snapshots, triggering Observations, delivery stats and drafted appeal text, so that I can file a strong appeal.
73. As a user, I want to print the Appeal Pack to PDF and download it as CSV/JSON, so that I can attach it.
74. As a user, I want step-by-step guidance for filing the appeal in WhatsApp Manager (Meta has no API), so that I know where to click.
75. As a user, I want a countdown to the 60-day appeal deadline, so that I don't miss it.

### BSP Reconciliation

76. As a BSP user, I want to upload my BSP invoice (CSV) or type its totals in a form, guided step by step, so that I can compare it.
77. As a BSP user, I want to see the gap between my BSP invoice and Meta's own prices, by Category and Market, so that hidden markup is exposed.

### Plans and billing

78. As a user, I want a free Plan (1 WABA, 1 Phone Number, Reclassification and quality Alerts), so that I can try the core value for free.
79. As a new user, I want a 14-day Pro trial without a card, falling back to Free afterwards, so that I can test everything without risk.
80. As a user, I want to upgrade to Starter, Pro or Agency, monthly or annually (2 months free), through a Paddle checkout, so that paying is easy and taxes are handled.
81. As a user in a discounted region, I want the regional price applied by my monitored Phone Numbers' country codes, so that the price is fair.
82. As a user, I want to enter a Discount Code at checkout, so that I can redeem an offer.
83. As one of the first 100 annual buyers, I want the founding-member price (40% off for life), so that I'm rewarded for joining early.
84. As a user over an Entitlement (WABAs, Phone Numbers, spend band, Lints), I want monitoring to keep running, with only an upgrade prompt, so that I'm never left blind.
85. As an agency, I want 10 WABAs included and a clear per-extra-WABA price, so that cost grows with my clients.
86. As a user, I want to manage my subscription, invoices and payment method in Paddle's customer portal, so that billing is self-service.
87. As a user, I want my Plan changes (upgrade, downgrade, cancel, payment failure) reflected in my Entitlements quickly, so that access matches what I pay.

### Admin (operator)

88. As the operator, I want the admin portal behind Cloudflare Access plus an admin role, so that only I can reach it.
89. As the operator, I want to list and search Workspaces and users, with their Plan, WABAs and health, so that I can support customers.
90. As the operator, I want to override a Workspace's Plan or Entitlements, so that I can handle special deals and support cases.
91. As the operator, I want to create, edit and expire Discount Codes (percent or amount, Plans, expiry, max uses, regions), saved in Paddle, so that I can run promotions.
92. As the operator, I want to upload a new Rate Card version with an effective date and see the version history, so that pricing stays current when Meta changes it.
93. As the operator, I want to edit Lint rules per language, so that Lint improves without a deploy.
94. As the operator, I want to edit default Alert thresholds and Playbook content (all languages), so that guidance stays accurate.
95. As the operator, I want feature flags, so that I can roll out Tech Provider mode and other features gradually.
96. As the operator, I want a system health view (free-tier usage, failed Alert deliveries, dead-letter counts, poll errors), so that I spot problems and cost risks early.
97. As the operator, I want the admin portal in English and Vietnamese, so that I can work in my language.

### Analytics and operations

98. As the operator, I want GA4, PostHog, Microsoft Clarity and Search Console wired up behind consent, so that I understand traffic, funnels (sign-up → connect WABA → first Alert) and SEO.
99. As the operator, I want errors from frontend and backend reported to Sentry, so that I fix bugs before users report them.
100. As the operator, I want an AWS budget alarm at $1 and log retention limits, so that the fixed cost stays $0.
101. As the operator, I want to deploy `dev` and `prod` stacks with one command, so that releases are repeatable.

### Developer (template reuse)

102. As a developer starting a new SaaS, I want to reuse the foundation (shared modules, workspace, billing, admin, frontend shells, landing, legal, analytics, deployment, docs and rules) as a template, so that I skip weeks of setup.
103. As a developer, I want project rules (architecture layers, single-table rules, i18n rules, TDD for domain) written down and enforced in CI, so that agents and humans keep the codebase consistent.
104. As a developer, I want to validate Meta webhooks locally through a tunnel and signed fixture replays, so that I test integrations early.

## Implementation Decisions

### Platform and architecture
- Rust on AWS Lambda (arm64), one Lambda per domain: `ingest`, `workspace`, `templates`, `spend`, `alerts`, `billing`, `admin`. Each binary handles its HTTP routes (axum via `lambda_http`), its SNS events and its schedule events, dispatched by event type (ADR-0001).
- Every feature follows clean architecture: presentation (handlers, schemas), domain (entities, use cases, repository traits — no infra dependencies, enforced in CI), data (repository implementations over datasources: db, cache, Meta API).
- Infra modules each hold their trait and implementations together, with implementations behind cargo features: db, event-bus, secrets, cipher, auth, notifier, payments, i18n, runtime, observability, meta-graph. Shared entities (e.g. user) live in a shared entities crate.
- LLM features use Rig directly, without our own wrapper traits. Providers are any OpenAI-compatible API, configured by base URL + key + model; there is no vendor-specific code. Cheap models by default. Rig version pinned exactly (ADR-0007). Long LLM runs are async jobs the frontend streams or polls. Agent tools are read-only and tenant-scoped.

### Data and storage
- One DynamoDB table (ADR-0002). Code sees a per-entity tables API with declared key schema and indexes. Allowed operations: get by key, query partition + sort range, query declared index, conditional put, atomic add, transactions ≤100 items. No scans, no free filters.
- Children are keyed under their parent so "all X of a parent" is one query (e.g. Templates under WABA).
- Webhook routing by Meta App Connection id needs a direct lookup item.
- Retention by TTL: raw payloads 30d, dedupe keys 7d, per-message billing state 35d. Category history, Template snapshots, Alerts and daily spend counters are kept.
- All Meta ids (`message_template_id`, `wamid`, phone ids) are strings end to end.

### Security
- Credentials: AES-256-GCM envelope encryption in the app. The master key is in SSM SecureString (standard tier). AAD = Workspace id + connection id. `key_version` for rotation. Never returned to clients except the last 4 characters.
- Webhook POST: verify `X-Hub-Signature-256` on the raw body with the connection's App Secret before parsing. GET: per-connection verify token, stored hashed.
- Lambdas exposed only via Function URLs with IAM auth. A TypeScript Cloudflare Worker routes `api.<domain>` paths to each Lambda and signs with SigV4; it also carries the Meta webhook with the raw body intact (ADR-0004).
- Own auth built in Rust (ADR-0009), part of the template: passwordless email code verified before account creation, Google login via OIDC, own access token + rotating refresh cookie (revocable), internal user ids mapped from Login Identities, disposable-domain blocklist, admin role on our own user. Two-Step Verification (TOTP + Recovery Codes, ticket 46); admin APIs need the admin role and a two-step verified session (`amr` has `otp`), and additionally Cloudflare Access on the portal and the admin API paths. No hosted auth vendor.
- A WABA belongs to at most one Workspace globally.

### Cross-domain events
- SNS topic with filter policies → domain Lambda subscriptions, retry + DLQ (ADR-0003). In-memory bus locally.
- Event flow:
  - `ingest` publishes normalized Observations (status, template category, quality, template quality).
  - `templates` and `spend` consume them.
  - Domains publish Alert-worthy signals; `alerts` consumes those.
  - `billing` publishes Entitlement changes.

### Data acquisition (ADR-0005)
- Three Data Modes behind one acquisition port: Polling, Webhook, Tech Provider.
- Every input becomes an Observation with a natural key, written with a conditional put (first writer wins):
  - whole payload: `sha256(body)`
  - message status: `(wamid, status)`
  - template category state: `(template_id, category, correct_category)`
- Coverage Watermark per (WABA, data kind): source, covered-until, last event time. Pollers skip covered windows.
- A daily Safety Poll always runs.
- Schedules (EventBridge Scheduler, one rule per job type, each run loops over WABAs):
  - Templates: daily, plus every 6h in the last 5 days of the month.
  - Quality: hourly.
  - `pricing_analytics`: every 30 min in polling-only mode, daily reconcile otherwise.
  - FX: daily.

### Billing state per message
- Remember `pricing` from any status.
- Bill once, on the first `delivered` or `read` that is billable. Never bill `sent → failed`.
- Support the post-2026-10-01 `pricing.type` / `subtype` values. Don't rely on `billable` (deprecated).
- Service free tier: 1,000 per calendar month per Phone Number, then Utility rate.
- Country from `recipient_id` (phone number parsing) → Market → Rate Card price for the version effective at message time. Unknown → unpriced.

### Money
- Rate Card: versioned CSV in the repo, loaded at deploy and uploadable in admin. List rates only.
- Workspace Currency: default = the WABA's Meta currency, user-changeable. Meta amounts kept in their original currency. Daily ECB FX rates (frankfurter.app) convert only when currencies differ.
- Budget day = Workspace local date at write time. Counters keyed by local date.
- Meta-Reported Spend from `pricing_analytics` (volume always; cost when Meta returns it). Without a webhook, spend = volume × Rate Card.

### Alerts
- Rule types and defaults:
  - Reclassification (Impending, Applied, or `correct_category` ≠ Category): immediate.
  - Frequency-Cap Failure: ≥20 per WABA in 15 min, 1h cooldown.
  - Quality Rating downgrade.
  - Budget: 80% and 100%, once per day each.
- Defaults are editable per Workspace and globally in admin.
- Alert states: open → acknowledged → resolved, auto-resolve where possible.
- Delivery: through an outbox with retries. Channels: Slack, Discord, Telegram, email (SES), Action Webhook (HMAC-signed, `suggested_action`, advisory).
- Texts localized with Fluent; locale from the user, per-Channel override.
- Playbook per Alert type, content in admin, all languages.

### Templates features
- Template snapshot (components + Category) stored at every change.
- Lint: rule engine (rules in DB per language) + LLM review. Monthly Lint Entitlement.
- Appeal Pack: assembled by backend, rendered printable by frontend, with an LLM-drafted appeal text and a 60-day countdown.
- Per-template analytics only after explicit opt-in consent.

### Commerce
- Paddle only, Merchant of Record (ADR-0006). Paddle webhooks → `billing` → Entitlements.
- Plans: Free, Starter $19/$190, Pro $49/$490, Agency $149/$1,490 incl. 10 WABAs + $9/extra ($6 from the 51st). Scale/Enterprise shown as "Contact us".
- Regional bands 0/-30/-50% by monitored Phone Number country codes. No monthly price under $15.
- 14-day Pro trial, no card. Founding member 40% off for life for the first 100 annual buyers.
- Discount Codes: managed in admin through the Paddle API, Paddle is the source of truth, local copy for display. No public deals page.
- Exceeding an Entitlement never stops monitoring.

### Frontend
- pnpm workspace: shared (UI kit, design tokens, i18n catalogs, analytics + consent, lint/ts/tailwind config) used by:
  - app: Next.js static export, next-intl
  - admin: Vite + React, react-i18next, en + vi
  - landing: Astro, single page + info pages
- All on Cloudflare Pages.
- Launch locales: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi`. Layout uses CSS logical properties so it is RTL-ready.
- Every UI change ships every locale, translated in a professional tone. Never-translated terms are kept in a glossary.
- Analytics: GA4, PostHog, Clarity, Search Console, behind one analytics package. Consent Mode v2; nothing loads before consent.
- Landing copy is written for end users (not lifted from internal docs). Legal pages are drafts, pending lawyer review.

### Deployment and operations
- Pulumi (TypeScript): stacks `dev`/`prod`, local file state (git-ignored), passphrase secrets provider. Builds each feature with cargo-lambda.
- Pulumi provisions: Lambdas + Function URLs, DynamoDB, SNS + DLQs (with alarms), Scheduler rules, SSM params, SES (domain identity with Easy DKIM; DNS records and the sandbox exit stay human steps), IAM, CloudWatch retention (14d), AWS Budgets, Cloudflare Pages projects, the Worker, Access.
- Sentry for frontend and backend. GitHub Actions CI.

### Template extraction (ADR-0008)
- After the foundation steps, copy everything generic into a separate template repo with a rename script. This repo then tracks it as `upstream`.
- Product-only parts (`ingest`, `templates`, `spend`, `alerts`, meta-graph, Rate Card) stay here.

## Testing Decisions

- **Good tests check external behavior only**: what goes in at a seam and what comes out (responses, stored state read back through the tables API, published events, outgoing HTTP). They never assert on internals, private functions, or key layouts. A refactor that keeps behavior must not break tests.
- **Seam 1, main: each Lambda's entry handler.**
  - Feed it HTTP requests, SNS events and schedule events. Infra is swapped for an in-memory db, an in-memory event bus, a fake clock, and a fake HTTP server standing in for Meta Graph, Paddle and Channels.
  - Covers most behavior: webhook verify + dedupe, Data Mode skip rules and Safety Poll, Reclassification Alerts, Budget and Frequency-Cap Alerts, Entitlements, Paddle webhook handling, Discount Codes, admin APIs.
- **Seam 2: domain use cases, only for dense pure logic.** Covers:
  - the per-message billing state machine (out-of-order, duplicates, `sent → failed`, read-without-delivered)
  - Rate Card / Market pricing (free Service tier, unpriced, version by date)
  - Reclassification detection (impending vs applied, missing `previous_category`)
  - Lint rules
  - Written test-first.
- **Seam 3: one contract suite per infra module trait**, run against both the in-memory and the real implementation (DynamoDB Local in Docker; SNS stub). Keeps Seam 1's fakes honest.
- **Seam 4: frontend.**
  - Playwright against app, admin and landing with the API mocked (MSW), plus a smoke run per locale.
  - A CI check for missing/extra i18n keys, and lint against literal UI strings.
- **Seam 5: edge Worker** routing and SigV4 signing, in Miniflare.
- Webhook fixtures are real-shaped Meta payloads, signed in tests with the fixture App Secret. A replay script sends them to a local server or through a tunnel.
- Repositories and datasources are not tested in isolation.
- Prior art: none. This is a greenfield repo; the first tests written in each seam become the pattern for the rest.

## Out of Scope

- Any automated action on the customer's systems (pausing campaigns, editing or deleting Templates, sending messages). The product is advisory only.
- Filing appeals with Meta through an API (none exists). Only the Appeal Pack + guidance are in scope.
- Meta volume-tier pricing in estimates (list rates only).
- Payment vendors other than Paddle; VND / local Vietnamese payments.
- Lifetime deals and a public deals page.
- Team invites and roles beyond owner (the model supports them later).
- Enterprise SAML SSO.
- Password login (email code + Google only for now).
- UI locales beyond the 6 launch ones (`ar`, `tr`, `de`, `fr` come later); admin beyond en/vi.
- Users bringing their own LLM API key.
- Custom domain purchase (decided later; free subdomains until then).
- Task/ticket breakdown (produced separately by to-tickets).

## Further Notes

- Build order: F0 skeleton/rules/docs/CI/local dev → F1 shared modules → P1 `ingest` webhook (early validation) → F2 workspace + own auth + shells → F3 billing → F4 landing + legal + analytics → F5 deployment → extract template → P2 Meta Graph + polling → P3 spend → P4 templates (Reclassification, Lint, Appeal Pack) → P5 alerts → P6 Tech Provider → P7 hardening + launch.
- Live tests still needed:
  - whether BSP-sent message statuses reach a second subscribed app
  - who owns the BSP Messaging Account under Meta's 2026 model
  - `pricing_analytics` latency
- Vendor/legal checks for the founder: Paddle Vietnam payout and wire fees; Vietnam tax threshold; lawyer review of legal pages; start Meta business verification early (Tech Provider).
- Confirm the exact cheap default model name ("Gemini Neon" was mentioned).
- Skills to install at frontend steps: ui-ux-pro-max-skill, landing-page-design.
- Meta changes its account model again in H1 2027 and H1 2028. Keep the Data Mode boundary clean.
