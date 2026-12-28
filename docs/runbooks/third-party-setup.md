# Third-party services: what to register and link

Checklist of outside accounts this project needs, what each is for, what to create there, and where the value goes (Pulumi config key, `pulumi config set [--secret] <key> ... -s <stack>`). All run on free plans; fixed cost $0/month.

Order: section 1 is needed for the first `dev` deploy. Section 2 before public launch (`prod`). Section 3 for product tickets still being built.

Details per stack and all config keys: `deployment/README.md`.

## 1. Needed for the first dev deploy

| # | Service | Why | What to do | Goes into |
|---|---|---|---|---|
| 1 | **AWS** (one account for dev + prod) | Lambdas, DynamoDB, SNS/SQS, Scheduler, SSM, SES, CloudWatch, Budgets | Create account, turn on MFA for root, create an admin IAM Identity Center user, then `aws login`. Check Lambda concurrency limit: `aws lambda get-account-settings` (if 10, request an increase in Service Quotas, free). | Shell credentials; `aws:region` (`us-east-1`) |
| 2 | **AWS SES** (inside AWS) | Sign-in code emails, alert emails | Needs a domain you control for DKIM (see #4). Deploy with `sesCreateIdentity: true` in dev, add the DKIM CNAMEs from `pulumi stack output sesDkimRecords`, plus SPF + DMARC. While in the sandbox, verify each test recipient. Then "Request production access". Guide: `docs/runbooks/auth.md` "SES". | `sesFromAddress` |
| 3 | **Cloudflare** | Edge Worker (API in front of Lambdas), Pages (app, admin, landing), Access (admin protection), DNS | Create account. Note the account id and the `workers.dev` subdomain. Activate **Zero Trust** once (free plan, pick a team name). Create an API token with: Workers Scripts Edit, Cloudflare Pages Edit, Access: Apps and Policies Edit, Access: Organizations/Identity Providers/Groups Edit (+ Zone DNS and Workers Routes Edit for a custom domain). | env `CLOUDFLARE_API_TOKEN`; `cloudflareAccountId`, `cloudflareWorkersSubdomain`, `edgeRateLimitNamespaceId` (`1001` dev / `1002` prod), `adminEmails` |
| 4 | **Domain** (registrar of your choice) | Email sender domain for SES; later `app.` / `api.` hosts | Buy one domain, move DNS to Cloudflare (free). Until then the sites use free `pages.dev` / `workers.dev` URLs, but SES still needs a domain to send from. | `sesFromAddress`, later `edgeHostname`, `cloudflareZoneId`, `authIssuer` |
| 5 | **Paddle sandbox** | Payments (Merchant of Record) | Sign up at sandbox-vendors.paddle.com. Create 3 products + 10 prices, API key, webhook destination, client-side token, default payment link. Step by step: `docs/runbooks/paddle-setup.md`. | `paddlePriceIds`, `paddleApiKey`, `paddleWebhookSecret`, `paddleClientToken`, `paddleEnvironment` |
| 6 | **Password manager** (yours) | Keep the Pulumi stack passphrase and key backups | Store `~/.config/waba-watchdog/pulumi-<stack>.passphrase` content. Losing it = losing all encrypted config. | — |

Generated locally, no account needed (`deployment/README.md` "First deploy"): `authSigningKey`, `authVerificationKeys`, `authCodeKey` (`make auth-keygen`), `cipherMasterKeys`, `phoneHashKey`, `checkoutBindingKey`, `budgetEmail`, `alarmEmail`. Confirm the two AWS subscription emails (budget, DLQ alarm) after the deploy.

## 2. Before public launch (prod)

| # | Service | Why | What to do | Goes into |
|---|---|---|---|---|
| 7 | **Paddle live** | Real payments | Sign up at vendors.paddle.com, pass identity verification and **domain approval** (needs live landing with pricing, Terms, Refund, Privacy). Repeat products/prices/keys as in sandbox. Check Vietnam payout and wire fees. | same keys in the `prod` stack, `paddleEnvironment: production` |
| 8 | **Google Cloud (OAuth)** | "Continue with Google" sign-in (optional; off when unset) | Create project, OAuth consent screen (External, app name, support email, privacy/terms URLs, authorized domain), OAuth client "Web application" with redirect URI `https://<api host>/auth/oidc/google/callback`. Publish the consent screen. Guide: `docs/runbooks/auth.md` "Google sign-in". | `googleClientId`, `oidcGoogleClientSecret` (secret) |
| 9 | **Sentry** | Error reports, frontend + backend (optional) | Create org + 4 projects (backend, app, admin, landing), copy DSNs. Free Developer plan. | `sentryDsnBackend`, `sentryDsnApp`, `sentryDsnAdmin`, `sentryDsnLanding` |
| 10 | **Google Analytics 4** | Traffic, funnel (behind consent) | Create property + web stream, copy Measurement ID `G-...`. | `ga4MeasurementId` |
| 11 | **PostHog** (US or EU cloud) | Product analytics, funnel | Create project, copy project API key and host. | `posthogKey`, `posthogHost` |
| 12 | **Microsoft Clarity** | Heatmaps / session replay (masked) | Create project, copy project id. | `clarityProjectId` |
| 13 | **Google Search Console** | SEO | Add the landing domain, verify with the HTML tag method. | `googleSiteVerification` |
| 14 | **GitHub** | Code, CI (Actions) | Repo exists (`agentslx/waba-watchdog`). Create a private repo for `saas-template`, push it, then repoint the `upstream` remote to it (ticket 19 notes). CI needs no secrets now. | — |
| 15 | **Lawyer** (not a service, but a human step) | Review Terms, Privacy, Refund pages | Also check Vietnam tax threshold. | — |

## 3. For product tickets being built

| # | Service | Ticket | Why | What to do |
|---|---|---|---|---|
| 16 | **Meta for Developers + Meta Business Manager** | 20, 21, 41 | Test the product against a real WABA | Developer account, a Business portfolio, a test app with the WhatsApp product, a test WABA + phone number, a **System User** with a read-only token (`whatsapp_business_management`). This is test data for you; customers bring their own tokens, nothing goes into Pulumi. |
| 17 | **Meta Business Verification + Tech Provider** | 41 (done) | One-click "connect with Meta" for customers (Tech Provider Data Mode) | Start early, it takes weeks: verify the business, become a Tech Provider, pass App Review for `whatsapp_business_management` + `whatsapp_business_messaging`, create the Embedded Signup configuration, set the app webhook (`<apiUrl>/webhooks/meta/tech-provider` + verify token). Pulumi: `metaAppId`, `metaConfigId` (public), secrets `metaAppSecret`, `metaWebhookVerifyToken`; then turn on flag `tech_provider` in admin. Steps: `meta-tech-provider.md`. |
| 18 | **LLM provider** (any OpenAI-compatible API) | 36, 37 | LLM lint review, Appeal Pack text. Users never bring keys. | Pick a cheap provider with an OpenAI-compatible Chat Completions API and JSON Schema output (suggested: Google Gemini, base URL `https://generativelanguage.googleapis.com/v1beta/openai`, model `gemini-2.5-flash-lite`), set a spend cap in its dashboard. Pulumi config: `llmBaseUrl`, `llmModel`, secret `llmApiKey` (SSM `llm_api_key`), optional `llmJsonSchema` (`deployment/README.md`). Unset = AI Lint unavailable, rule Lint still works. |
| 19 | **Telegram bot** | 25 (done) | Telegram Alert Channels (one product bot for every Workspace) | In Telegram, open @BotFather: `/newbot`, pick a name and a username ending in `bot`, keep the token. Optional: `/setdescription`, `/setuserpic`. Keep privacy mode on (default) and set **no webhook**: chat linking reads the bot's messages with `getUpdates` (a webhook makes linking fail with `telegram_link_not_found`/pending). Pulumi: `telegramBotUsername` (public, without `@`) and secret `telegramBotToken` (SSM `telegram_bot_token`, `alerts` only), then `pulumi up`. Unset = Telegram hidden as unavailable. Users link a chat in the app (Alerts, Channels, Add Telegram): the app shows `t.me/<bot>?start=<code>` (private chat) or `?startgroup=<code>` (group); the chat that sends the code becomes the Channel. Rotate: `/revoke` in @BotFather, set the new token, `pulumi up`. |
| 20 | **Slack / Discord** | 25 (done) | Alert Channels | Nothing to register: users paste their own incoming webhook URL (Slack: an app with Incoming Webhooks in their workspace, URL `https://hooks.slack.com/services/...`; Discord: channel settings, Integrations, Webhooks, URL `https://discord.com/api/webhooks/...` or `discordapp.com`). Only these hosts and paths, https, are accepted (SSRF guard, redirects off); URLs are sealed with `cipherMasterKeys` and shown masked. No Pulumi config. |
| 21 | **frankfurter.app** (ECB FX rates) | 30 | Daily FX for Workspace Currency | Nothing: free, no key. |
| 22 | **Meta Rate Card** (public download) | 28 (done) | Prices for Estimated Spend | No account. Download Meta's "USD list rates" CSV (current card, and the next one when announced), convert to `backend/features/spend/rate_cards/` format, upload in admin (Rate Card page) or commit. The built-in card has real rates for 14 of 47 Markets only; other Markets show as unpriced. |

## Quick status template

Copy and tick:

```
[ ] 1 AWS account + admin login     [ ] 8  Google OAuth client
[ ] 2 SES domain verified + prod    [ ] 9  Sentry DSNs
[ ] 3 Cloudflare + Zero Trust       [ ] 10 GA4  [ ] 11 PostHog  [ ] 12 Clarity  [ ] 13 Search Console
[ ] 4 Domain on Cloudflare DNS      [ ] 14 GitHub saas-template repo
[ ] 5 Paddle sandbox                [ ] 15 Lawyer review
[ ] 6 Passphrase in password mgr    [ ] 16 Meta test WABA + system user
[ ] 7 Paddle live                   [ ] 17 Meta business verification + Tech Provider
                                    [ ] 18 LLM provider  [ ] 19 Telegram bot
```
