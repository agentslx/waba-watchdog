# Frontend rules

pnpm workspace. `shared/config` (eslint, tsconfig, tailwind preset), `shared/ui` (design tokens + UI kit), `shared/auth` (email-code login client, session store, code form, MSW fake), `shared/i18n` (catalogs, glossary, locales, format helpers), `shared/plans` (Plan catalog: prices, Entitlements, features, regional bands), `shared/analytics` (consent + GA4/PostHog/Clarity, see "Analytics"), `shared/monitoring` (Sentry errors only: `startMonitoring(env)` lazy-loads `@sentry/browser` when a DSN is set, PII scrubbed in `scrub.ts`, no replay/tracing/sessions; env `NEXT_PUBLIC_`/`VITE_`/`PUBLIC_` + `SENTRY_DSN`, `SENTRY_ENVIRONMENT`, `SENTRY_RELEASE`; never add another error SDK), `app` (Next.js static export, next-intl), `landing` (Astro static marketing site), `admin` (Vite + React SPA, react-i18next, operators only).

Commands (repo root): `make fe-install`, `make fe-dev`, `make fe-dev-landing`, `make fe-dev-admin`, `make fe-lint` (i18n check + ESLint + logical CSS + typecheck), `make fe-test` (Vitest), `make fe-build`, `make fe-e2e` (Playwright smoke on the static build). CI runs `fe-lint`, `fe-test`, `fe-build`, `fe-e2e`.

Security headers: each site build ends with `write-security-headers <site> <outDir>` (`shared/config/scripts/security-headers.mjs`): Cloudflare Pages `_headers` (CSP, `frame-ancestors 'none'`, `X-Frame-Options: DENY`, `nosniff`, `Referrer-Policy`, HSTS) from the same public build env (API origins, Sentry DSN -> `connect-src` + `report-uri`, analytics hosts only for configured providers, Paddle in the app), plus `.serve-headers.json` so Playwright serves the build with the same headers; the e2e fixtures fail any test with a CSP violation. A new third-party script, frame or API host needs an entry there. `CSP_REPORT_ONLY=1` at build sends the policy report-only. The app CSP has `script-src 'unsafe-inline'` (Next static export inlines per-page RSC scripts, no nonce possible on static hosting); admin and landing allow inline scripts by build-time sha256 only.

## Auth and API

- Own login (ADR-0009, backend `auth` Lambda, runbook `docs/runbooks/auth.md`): email -> 6-digit emailed code -> session. `@waba/auth`: `createAuthClient` (POST `/auth/{request-code,verify-code,refresh,logout,logout-all}`, `credentials: "include"`, CSRF header `X-Requested-With: fetch`), `SessionStore` (access token in memory only, never in storage; restore on load via the HttpOnly refresh cookie; single-flight refresh 30 s before expiry; refreshes single-flight in a tab and across tabs (`tabs.ts`: Web Locks, else a localStorage lock; the new session is shared on `BroadcastChannel`; a sign-out in one tab signs out the other tabs), since the cookie rotates on every use and reuse revokes the session after a 30 s grace), `EmailCodeForm` (`@waba/auth/react`, labels as props), `MockAuthApi` (`@waba/auth/testing`).
- Two-Step Verification (TOTP, ticket 46): `verifyCode` returns `{mfa_required}` for users with TOTP and the store becomes `mfaPending` (from Google: `?auth_mfa=required`, `readMfaPending` then `store.markMfaPending()`); `MfaCodeForm` finishes with `store.verifyMfa(code)` (TOTP or Recovery Code); the app shows it on the sign-in page (`auth-panels.tsx`, `two-step.tsx`), the admin in `MfaChallengePanel`. Settings calls (`client.totpStatus/startTotpEnrollment/confirmTotp/regenerateRecoveryCodes/disableTotp`) take the access token; after turning it on or off call `store.reload()`. `TotpQrCode` draws the `otpauth://` URI locally (`uqr`), `RecoveryCodeList`. Mock: `MOCK_TOTP_CODE`, `mockRecoveryCodes(n)`, `seedUser(email, roles, {totp})`, `startSession(email, roles, {mfa})` (admins default to a verified session). Shared settings parts with labels as props in `@waba/auth/two-step` (`TwoStepSettings`, `TotpSetup`, `RecoveryCodesPanel`, `useAuthCall`); both Profile pages use them. Required in admin, optional in the app (Profile page).
- "Continue with Google": shown when `NEXT_PUBLIC_AUTH_PROVIDERS` / `VITE_AUTH_PROVIDERS` contains `google` (Pulumi sets it with `googleClientId`). `GoogleSignInLink` (a full-page link to `oidcStartUrl(authApiUrl, "google", thisPage)`); the backend sends the browser back signed in (session restored from the cookie) or with `?auth_error=<code>` (`readOidcError`, shown as `errors.<code>`, then removed from the URL). Mock: `api.auth.googleOutcome = {email} | {error}`.
- Auth mode at build time (`app/src/lib/config.ts`): `NEXT_PUBLIC_AUTH_MODE` = `email` (default) | `dev` (dev-only sign-in without backend or email; `make fe-dev` sets it; refused with `NEXT_PUBLIC_APP_ENV=production`). Auth API origin `NEXT_PUBLIC_AUTH_API_URL` (else `NEXT_PUBLIC_API_URL`, else `http://localhost:8085`). Builds and e2e use `email` against MSW.
- Auth context and providers are shared (`@waba/auth/react`: `Auth`, `useAuth`, `EmailAuthProvider`, `DevAuthProvider`, `useProviderError`; `lib/auth/*` re-export them). Components use `useAuth()` (status, email, `mfaPending`, `getToken`, `signOut`, `signOutEverywhere`, `store`). Signed-in pages live under `app/[locale]/(app)/` behind `WorkspaceGate` (sign-in redirect, provisioning, onboarding, saved language); `useProfile()` (`lib/profile.tsx`) gives the Profile (user, Member, Workspace). A verified code with `new_user` goes to onboarding.
- API calls go through `lib/api.ts` wrapped in `authorized(auth, call)` (on 401: one silent refresh + one retry, then `unauthorized`); errors are `ApiError.code`, shown with `t("errors.<code>")`. The request/parse core is shared (`@waba/auth` `createJsonApi`, `http.ts`); main response bodies are checked at the client edge with small decoders (`check.shape`, `decoder`), a changed body fails as `generic`.
- Billing (`GET /billing`: Plan, trial, Entitlement usage) loads in `BillingProvider` (`lib/billing.tsx`, `useBilling()`) and never blocks the app; over an Entitlement only shows an upgrade prompt. API origin `NEXT_PUBLIC_BILLING_API_URL` (else `NEXT_PUBLIC_API_URL`, else `http://localhost:8083`); upgrade links go to the in-app pricing `/plan/pricing` (`PRICING_PATH`).
- Checkout: Paddle.js overlay (`lib/paddle.ts`, loaded from Paddle's CDN on the first checkout), arguments priced by `POST /billing/checkout`; `NEXT_PUBLIC_PADDLE_CLIENT_TOKEN` + `NEXT_PUBLIC_PADDLE_ENV` (`docs/runbooks/paddle-setup.md`). Portal: `ManageBillingButton`. Discount Code (ticket 11): the pricing page has a collapsed code field; the code goes in `discount_code` of the checkout, the backend validates it (422 `discount_code_invalid|expired|used_up|not_applicable`, shown next to the field) and Paddle.js gets `discountCode`. Founding-member offer: `GET /billing` `founding_offer{available, percent_off, member}`; while `available`, annual cards show the founding price and the checkout returns `discount_id` (Paddle.js `discountId`); a code entered by the user replaces it. Tests: Vitest mocks `@/lib/paddle` and `@/lib/redirect`; Playwright replaces the Paddle.js script (`e2e/pricing.spec.ts`), `make fe-e2e` builds with a fake token. `@waba/plans` writes `shared/plans/catalog.json` for the backend: after a catalog change run `pnpm --filter @waba/plans export:catalog` (a test fails otherwise).
- Lint (ticket 35): `/templates/lint` (`components/lint-workbench.tsx`, client `lib/lint-api.ts`, `templates` Lambda, API origin `NEXT_PUBLIC_TEMPLATES_API_URL`, else `NEXT_PUBLIC_API_URL`, else `http://localhost:8086`). Paste a Template draft + variable samples; findings carry code point offsets (`segments` splits text for `<mark>`s; overlaps kept), a `signal` (explained by `lint.signals.<signal>`), a rewrite in the Template's language. Shows this month's usage; 403 `lint_not_in_plan` / 429 `lint_limit_reached` show an upgrade link. Picking a synced Template comes with ticket 22. Mock: `MOCK_LINT_PHRASES`, `setLintLimit`, `api.lints`.
- Tests mock the API with MSW: `test/mock-api.ts` (includes `MockAuthApi` as `api.auth`: code `MOCK_CODE`, `expireCode`, `expireAccessTokens`, `setRateLimited`, `startSession`; Vitest `msw/node`, Playwright `e2e/fixtures.ts` with `signIn(email)` = a live refresh-cookie session).

## i18n (hard rule)

- Every UI change ships all 6 app locales in the same change: `en`, `es-419`, `pt-BR`, `id`, `zh-CN`, `vi`. Admin: `en`, `vi` (`messages/admin/`).
- Translate professionally: native, business tone, the way a local B2B SaaS writes. No word-by-word or machine-literal phrasing. Same term, same translation across a locale (look at existing keys first).
- Never translate glossary terms (`shared/i18n/src/glossary.ts`: product name, Meta, WhatsApp, WABA, BSP, Category names Marketing/Utility/Authentication/Service, Channel brands). `pnpm i18n:check` fails if a translation drops one.
- Domain words come from root `CONTEXT.md` (Alert, Workspace, Template, Estimated Spend, ...). Avoid the listed synonyms in every language.
- No literal UI strings in components. ESLint (`i18next/no-literal-string`) fails on JSX text and user-facing attributes (`title`, `alt`, `aria-label`, `placeholder`, `label`, ...). Data that is not translatable (locale autonyms) lives in code, not JSX literals.
- Numbers, money, dates: `formatNumber` / `formatCurrency` / `formatPercent` / `formatDate` / `formatDateTime` from `@waba/i18n` (or next-intl `useFormatter`). Never format by hand. Money uses the Workspace Currency; dates use the Workspace time zone.
- Plurals and variables: ICU syntax (`{count, plural, one {# Alert} other {# Alerts}}`). Arguments must match en (checked).

### Add a key

1. Add it to `shared/i18n/messages/app/en.json` (landing: `messages/landing/en.json`).
2. Add the translated value to the 5 other files, same path.
3. Use it: `const t = useTranslations("section"); t("key")` (keys are type-checked against en).
4. `make fe-lint`.

### Add a locale

1. Append it to `APP_LOCALES` and `LOCALE_INFO` (autonym, `dir`) in `shared/i18n/src/locales.ts`.
2. Add `messages/app/<locale>.json` (full translation) and import it in `src/messages.ts`.
3. Add any formatting test cases worth having, run `make fe-lint fe-test fe-e2e` (the smoke suite loops over all locales).

## Layout and styling

- Logical CSS only, so RTL (`ar`, `he`) works: `ms/me`, `ps/pe`, `start/end`, `border-s/e`, `rounded-s/e`, `text-start/end`. ESLint blocks `ml-*`, `pr-*`, `left-*`, `text-left`, ...; `check-logical-css` blocks `margin-left` etc. in CSS.
- Mirror directional icons with `rtl:-scale-x-100`; never mirror logos or chart time axes. Wrap ids, phone numbers and template names in `<bdi>`.
- Dev-only RTL check: `make fe-dev`, Profile page, "Developer tools", tick "RTL preview".
- Colors, radius, shadows, layout sizes only from tokens (`shared/ui/src/tokens.css`), never raw hex. Status color always comes with text or an icon.
- UI kit components take translated strings as props; they contain no text.

## Add a page

1. `app/src/app/[locale]/<name>/page.tsx`: call `setRequestLocale(locale)`, use `getTranslations`, export `generateMetadata` with a translated title.
2. Add its strings in all 6 catalogs; add a nav item in `app/src/components/app-shell.tsx` if needed.

Shell (`@waba/ui` `SidebarShell`, app and admin): main nav items at the top of the rail, the Profile entry (initial + email) pinned at the bottom; no header on desktop, only the menu button on small screens (accessible drawer: focus in, Tab trapped, Escape, focus back, page inert). Keep optional or personal controls (language, sign out, Two-Step Verification, dev tools) on the Profile page, never in the header or rail. Sign-in, sign-up and onboarding pages (`CenteredLayout`) keep a language select.
3. Add the page to `PAGES` in `app/e2e/smoke.spec.ts`.

## Analytics and consent (`shared/analytics`)

- Nothing loads, stores or sends before consent. Never add a tracking script or SDK directly; add a provider in `shared/analytics/src/providers` behind the consent gate.
- Events: only names in `ANALYTICS_EVENTS` / `AnalyticsEvents` (`src/events.ts`), typed props, no PII (opaque ids only). App: `track()` from `app/src/lib/analytics.ts`.
- Session replay masking is set in code: PostHog `maskAllInputs` + `maskTextSelector: "*"`, Clarity `data-clarity-mask` on `<html>` at consent (`maskAllText`, default on; only landing turns it off). Never rely on dashboard settings alone.
- Providers come from public env vars (app `NEXT_PUBLIC_`, landing `PUBLIC_`): `GA4_MEASUREMENT_ID`, `POSTHOG_KEY`, `POSTHOG_HOST`, `CLARITY_PROJECT_ID`; none set = no-op. Landing also `PUBLIC_GOOGLE_SITE_VERIFICATION`.
- Banner: `ConsentBanner` (`@waba/analytics/react`), strings from the `consent` catalog section. Any element with `data-consent-settings` reopens the preferences. Choice: localStorage `waba_consent`.
- e2e: `make fe-e2e` builds with fake ids; `e2e/consent.spec.ts` checks gating. Other suites start with a stored "reject all" (`playwright.config.ts` storageState).

## Landing (`landing/`, Astro)

- One page per locale: `en` at `/`, others at `/<locale>/` (`src/pages`). Sections are `.astro` components in `src/components`; only the pricing toggle and ROI calculator are React islands (`client:visible`).
- Strings: `getTranslator(locale)` (ICU, `src/lib/i18n.ts`) in `.astro`. Islands import `src/lib/translator.ts` and get only their catalog section as props, never the whole catalog. ESLint literal-string and logical-class rules also run on `.astro`.
- Plans and prices come from `@waba/plans`, never hard-coded. Meta rates for proof and ROI live in `src/lib/rates.ts` (Meta USD rate card, source in the file); update them when Meta publishes a new card.
- Visual rules: landing-page-design skill (named text styles `heading-1`, `body-6`, ... in `src/styles/global.css`, Phosphor icons via `Icon.astro`, base curve `ease-settle`), on top of the shared tokens.
- SEO: `Layout.astro` sets per-locale title/description, canonical, hreflang (+ x-default), Open Graph; `sitemap.xml` and `robots.txt` are endpoints. `PUBLIC_SITE_URL` / `PUBLIC_APP_URL` override the Pages subdomains. OG image: `node scripts/og-image.mjs`.
- Info and legal pages: `/<page>/` and `/<locale>/<page>/` (slugs in `src/lib/links.ts`). Legal texts live in `shared/i18n/messages/legal/<locale>.json` (English governs), rendered generically by `LegalPage.astro` (`p*` keys = paragraphs, `ul*` = lists). Company name, emails, governing law etc. are ICU arguments filled from `src/lib/legal-config.ts` only; bump `LEGAL_LAST_UPDATED` on text changes. Drafts pending lawyer review: `landing/LEGAL_REVIEW.md`.
- Smoke: `landing/e2e/smoke.spec.ts` loops over all locales (render, pricing toggle, ROI calculator, 390px width, every info/legal page, footer links, localized 404).

## Admin (`admin/`, Vite + React)

- SPA in `dist/` (Cloudflare Pages, behind Cloudflare Access). The admin API paths are behind Access too: with `VITE_API_ACCESS=cloudflare` (Pulumi) calls send `credentials: "include"` and a failed call opens the Access login once (`lib/access.ts`, `errors.access_required`). Sections `/workspaces`, `/users`, `/discounts` (Discount Codes in Paddle + founding-member counter; `?open=new` creates, billing admin routes), `/lint-rules` (Lint rules per language, `?language=`, `?open=<id>|new`; `templates` admin routes), `/flags`, `/audit` (`?workspace=`), `/health`, `/profile` (email, language, Two-Step Verification, sign out; `/security` redirects there); `?q=` (search) and `?open=<id>` (detail drawer) live in the URL (`src/lib/router.tsx`, history API, no router package).
- Same login as the app (`@waba/auth`, email code): `VITE_AUTH_MODE` = `email` (default) | `dev` (`make fe-dev-admin` sets it; refused with `VITE_APP_ENV=production`). `VITE_API_URL` = `admin` Lambda (default `http://localhost:8084`), `VITE_AUTH_API_URL` = `auth` Lambda (default `http://localhost:8085`); `VITE_BILLING_API_URL` = `billing` Lambda for Plan overrides in the Workspace drawer (default `http://localhost:8083`); `VITE_TEMPLATES_API_URL` = `templates` Lambda for Lint rules (default `http://localhost:8086`). `AdminGate` asks `GET /admin/me`; the backend decides on the role (403 -> refusal screen; role = `admin` on our user, set with `make make-admin EMAIL=...`) and on Two-Step Verification (403 `mfa_enrollment_required` -> `TotpEnrollmentPanel` first, `mfa_required` -> sign in again; step 2 of the sign-in: `MfaChallengePanel`). `/profile`: regenerate Recovery Codes, turn TOTP off. Tests: `src/two-factor.test.tsx`, `e2e/two-factor.spec.ts`.
- Strings: `messages/admin/{en,vi}.json` (ICU via `i18next-icu`), `useTranslation()` + `t("section.key")`, keys type-checked against en (`src/i18next.d.ts`). Language saved in `localStorage["waba.adminLocale"]`. Times are shown in UTC (`components/format.tsx`).
- Lists: `useCursorList` (cursor stack, Previous/Next) + `ListFrame` / `SearchBox` (300 ms debounce) / `Drawer` (native modal `<dialog>`) in `components/list-parts.tsx`.
- One-shot loads and writes: `useLoad` / `useAction` (`lib/use-load.ts`).
- Tests: Vitest `src/app.test.tsx` (dev mode), `src/login.test.tsx` (email code), `src/ops.test.tsx` over the MSW fake `test/mock-api.ts` (also fakes the `billing` admin routes: overrides, Discount Codes, founding offer; it must not import values from `src/lib/*`, Playwright loads it without Vite env); Playwright `e2e/smoke.spec.ts`, `e2e/ops.spec.ts` loop over en + vi (`signIn(email, {admin, locale})` in `e2e/fixtures.ts`).
