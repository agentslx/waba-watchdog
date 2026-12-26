# 15 — Analytics package and consent banner

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Landing and app load GA4, PostHog and Microsoft Clarity only after consent (Google Consent Mode v2), Search Console is verified, and the main funnel (sign-up → connect WABA → first Alert) is tracked.

**Blocked by:** 13, 07

**Status:** done

- [x] Shared analytics package with one interface; providers configured by env
- [x] Consent banner in all locales; nothing loads before consent; choice stored and changeable
- [x] Funnel events defined and emitted from the app
- [x] Search Console verification tag on landing
- [x] Tests: no analytics network calls before consent

## Comments

**Done (agent).** New package `@waba/analytics` (`frontend/shared/analytics`), wired into app and landing.

### Package

- `createAnalytics({providers, consent})` -> `track(event, props)`, `page(path?)`, `identify(userId)` (opaque id only). No provider configured -> `noopAnalytics`. `getAnalytics(config)` = page singleton from env.
- Consent: state machine `undecided -> decided(choice)` (`acceptAll` / `rejectAll` / `save` / `reset`), categories `analytics` and `functional` (strictly necessary always on). Stored in **localStorage `waba_consent`** (not a cookie) as `{v, analytics, functional, at}`; re-asked after 365 days or when `CONSENT_VERSION` is bumped. Instances on a page and other tabs stay in sync.
- Gating: before a decision calls are held in memory (max 50, nothing loaded/stored/sent); accept -> providers load and held calls replay; reject -> dropped; later withdrawal -> providers revoke (consent update denied, cookies `_ga*`, `_clck/_clsk`, `ph_*` cleared).
- GA4: gtag.js fetched only after consent; Consent Mode v2 `default` all denied (ad_* stay denied), then `update analytics_storage: granted`; `send_page_view:false`, page views via `page()`.
- PostHog: `posthog-js` dynamically imported only after consent (so no request, storage or replay before); `autocapture:false`, `person_profiles: identified_only`, inputs masked in replay, surveys off.
- Clarity: tag loaded after consent, then `consentv2 {analytics_Storage: granted, ad_Storage: denied}`; withdrawal -> denied. Set masking to Strict in the Clarity project.
- UI: `ConsentBanner` (`@waba/analytics/react`): bottom region, Accept all / Reject all equal weight, Customize; native `<dialog>` with switches; any `[data-consent-settings]` element or `openConsentPreferences()` reopens it. Strings: `consent` section in app + landing catalogs (6 locales). Footer "Cookie settings" in landing footer bottom bar, app shell footer and centered layout footer.
- Cookie Policy link: landing `pageUrl(locale, "cookies")` (en `/cookies/`, others `/<locale>/cookies/`); app links to `NEXT_PUBLIC_SITE_URL` + same path.

### Env vars (public, build time; malformed values are ignored)

| App | Landing | Value |
|---|---|---|
| `NEXT_PUBLIC_GA4_MEASUREMENT_ID` | `PUBLIC_GA4_MEASUREMENT_ID` | `G-XXXXXXX` |
| `NEXT_PUBLIC_POSTHOG_KEY` | `PUBLIC_POSTHOG_KEY` | `phc_...` |
| `NEXT_PUBLIC_POSTHOG_HOST` | `PUBLIC_POSTHOG_HOST` | default `https://eu.i.posthog.com` (US: `https://us.i.posthog.com`), https only |
| `NEXT_PUBLIC_CLARITY_PROJECT_ID` | `PUBLIC_CLARITY_PROJECT_ID` | Clarity project id |
| `NEXT_PUBLIC_SITE_URL` | - | landing origin for the Cookie Policy link (default `https://waba-watchdog.pages.dev`) |
| - | `PUBLIC_GOOGLE_SITE_VERIFICATION` | Search Console HTML-tag token -> `<meta name="google-site-verification">` |

### Events (`shared/analytics/src/events.ts`, `ANALYTICS_EVENTS`)

| Event | Props | Emitted |
|---|---|---|
| `sign_up_completed` | `locale` | onboarding gate sees a not-yet-onboarded Workspace (once per user per page load) |
| `onboarding_completed` | `locale` | onboarding form saved |
| `waba_connected` | `mode: polling \| webhook` | placeholder `trackWabaConnected()` in `app/src/lib/analytics.ts` (tickets 20/21) |
| `first_alert_received` | `alert_type` | placeholder `trackFirstAlertReceived()` (ticket 23) |

`identify(user.id)` once the Account loads; page views on every route change (app) / page load (landing).

### Tests

- Vitest (`shared/analytics`, 15): state machine, storage round trip/expiry/version/malformed, store sync, gating (hold/replay/drop/revoke/re-grant, functional-only), env validation, real providers inject no script and touch no global or cookie before consent, Consent Mode default-denied order.
- Playwright `app/e2e/consent.spec.ts`, `landing/e2e/consent.spec.ts`: provider domains stubbed; no request and no cookie before consent, all 3 providers after accept, none after reject (also next page view), customize + footer reopen, banner per locale with Cookie Policy href, verification meta. `make fe-e2e` builds with fake ids (Makefile); other suites start with stored "reject all" via `storageState`.

### Open

- Landing and app are on different `pages.dev` subdomains, so each asks for consent separately. With a real domain a shared cookie on the parent domain could carry one choice (ticket 18).
- Cookie Policy (ticket 14) should list: `waba_consent` (localStorage, necessary), GA4 `_ga*`, Clarity `_clck/_clsk` (+ `clarity.ms` cookies), PostHog `ph_*` (cookie + localStorage).
- `functional` category has no consumer yet (language is in the URL / Account); kept for later preferences.
- Real ids not tested (none available); verify in GA4 DebugView / PostHog live events / Clarity after deploy. Translations by the agent; native review before launch.
