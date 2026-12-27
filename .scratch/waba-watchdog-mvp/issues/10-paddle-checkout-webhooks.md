# 10 — Paddle checkout, webhooks and customer portal

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** A user picks Starter, Pro or Agency (monthly or annual) on the app's pricing page, pays in Paddle checkout, and their Entitlements update. Upgrades, downgrades, cancellations and payment failures from Paddle webhooks are reflected; the user can open Paddle's customer portal.

**Blocked by:** 09

**Status:** done

- [x] Paddle impl of `payments` module (sandbox for dev)
- [x] Paddle webhook endpoint verifies Paddle signature, dedupes events, maps subscription states to Plan + Entitlements
- [x] Agency extra-WABA pricing (+$9, $6 from 51st) as quantity
- [x] App pricing page with monthly/annual toggle, highlighted Pro, prices from shared Plan catalog
- [x] Customer portal link
- [x] Seam-1 tests with recorded Paddle webhook fixtures (duplicate, out-of-order events)

## Comments

> **Superseded in parts (2026-12-27, code review SP-10).** The text below is history; where it differs, this note and the code win.
> - Webhook dedupe no longer claims first: billing checks the event id, applies and publishes, and marks it (`billing_webhook_event`) only after success (`backend/features/billing/src/domain/usecases/handle_payment_event.rs`).


**Done (agent).** Built:

### `infra-payments` (Paddle)
- New feature `paddle`: `paddle::Paddle` (reqwest + rustls). API v1: `Authorization: Bearer`, `Paddle-Version: 1`. Base URL `SANDBOX_API` or `LIVE_API`, chosen by `PADDLE_ENV`.
- Port changes:
  - `create_checkout` is now sync. It returns the Paddle.js arguments `Checkout{items[{price_id, quantity}], workspace_id, customer Id|Email, discount_code, locale, success_url}` and makes no API call.
  - New `change_subscription` (PATCH, `prorated_immediately`).
  - `WebhookEvent.occurred_at_ms` is now in milliseconds, because Paddle sends several events in the same second.
  - New event type `TransactionPaymentFailed`.
- Webhook check:
  - `Paddle-Signature` `ts=..;h1=..` = HMAC-SHA256 over `ts:rawbody`, compared in constant time (`verify_slice`).
  - Any `h1` may match (secret rotation).
  - `ts` must be within `tolerance_secs` (default 300) of `infra-clock`.
- Price ids: `PriceBook::parse(PADDLE_PRICE_IDS)` needs all 10 keys.
- Checkout locale: en, es (for es-419), pt-BR, zh-Hans (for zh-CN). Paddle has no vi or id checkout, so those get the browser default.
- Tests:
  - `tests/contract.rs` runs every case on memory and on Paddle (wiremock + Paddle-shaped JSON in `tests/support`).
  - `tests/paddle.rs` covers tiers, locales, tolerance, rotation, malformed bodies, headers and 5xx.

### Agency pricing as quantities
- Paddle has no tiered prices. So a checkout is the base price x1, plus "extra WABA" x`min(N,50)-10`, plus "bulk WABA" x`N-50`. Annual is 10x monthly.
- The catalog models this as `extraWaba{included 10, monthlyUsd 9, bulkFrom 51, bulkMonthlyUsd 6, max 1000}`.
- `catalog.json` now carries `extra_waba` for Agency. `tests/catalog.rs` checks it against `AGENCY_INCLUDED_WABAS`, `AGENCY_BULK_FROM` and `AGENCY_MAX_WABAS`.
- On a paid Agency Subscription, the WABA Entitlement is the number bought (never below 10).

### `billing`
- Routes:
  - `POST /billing/checkout {plan, cycle, wabas?, locale, discount_code?}` -> Paddle.js args.
    - 422 `invalid_plan` (Free, Scale, Enterprise) or `invalid_quantity` (Agency below 10 or above 1000).
    - 409 `subscription_exists`.
    - After a cancel, it reuses the Paddle customer.
  - `POST /billing/subscription {plan, cycle, wabas?}` changes a live Subscription and returns the new `GET /billing` body. Errors: 409 `no_subscription`, 422 `already_on_plan`.
  - `POST /billing/portal` -> `{url}`. 404 `no_subscription`; 503 `payments_unavailable`.
  - `POST /billing/webhooks/paddle` reads the raw body. Answers:
    - 200 `{"status": processed|duplicate|ignored}`
    - 401 `invalid_signature`
    - 400 `invalid_body`: signed but unreadable, for example a price that is not in the price book.
    - 5xx: Paddle retries.
- `GET /billing` gains `subscription{plan, cycle, status, wabas, current_period_ends_at, cancel_at_period_end}|null`.
- CORS now allows POST.
- Webhook flow:
  1. Claim the event id in `billing_webhook_event` (conditional put, 30-day TTL).
  2. Publish, then save.
  3. On error the claim is released, so the retry runs again. *(Superseded, see the note under Comments.)*
- State: `PlanState.subscription` holds the newest snapshot by provider event time (`apply_subscription`, Seam 2 in `tests/subscription_rules.rs`).
  - Same Subscription: only newer facts count.
  - Another Subscription: it replaces a live one only if it is live and newer; it always replaces an ended one.
  - active, trialing and past_due keep the Subscription's Plan. paused and canceled give Free.
  - A cancel at period end keeps the Plan.
  - A purchase ends a running trial at the payment time.
  - `entitlements.changed` (reason `plan_changed`) is published only when the Plan or Entitlements change, not for past_due or a scheduled cancel.
- Config:
  - `PAYMENTS_PROVIDER=paddle|memory`. Default memory; prod refuses memory.
  - `PADDLE_ENV`, `PADDLE_PRICE_IDS`, `PADDLE_SIGNATURE_TOLERANCE_SECS`, `APP_URL`.
  - Secrets `paddle_api_key` and `paddle_webhook_secret` (added to `infra_secrets::names`).
- Seam 1 (`tests/payments.rs`, 19 cases) uses recorded-shape fixtures in `tests/fixtures/paddle_webhooks/` and the fake clock. Cases:
  - valid, forged, missing, stale and tampered signatures
  - duplicate
  - out of order: past_due after canceled; created after updated
  - upgrade to Agency 12 WABAs, downgrade to Starter, cancel scheduled then canceled, past_due
  - transaction events and a Subscription without a Workspace are ignored
  - checkout, portal (wiremock), Plan change (wiremock PATCH), auth

### App
- `/<locale>/plan/pricing/`:
  - Monthly/annual toggle; Pro highlighted ("Most popular").
  - Prices and limits come from `@waba/plans`, including `agencyPrice`. Agency has a WABA input with validation.
  - Contact sales card for Scale/Enterprise.
  - Without a Subscription: "Choose" -> `POST /billing/checkout` -> Paddle.js overlay (`lib/paddle.ts`, loaded from the CDN only on click, sandbox via `Paddle.Environment.set`).
  - Checkout states:
    - completed: success notice, then re-reads billing up to 10 times.
    - closed: "not charged".
    - unavailable or error: translated error.
  - With a Subscription: "Switch to X" -> confirmation -> `POST /billing/subscription`. The Free card sends the user to the portal to cancel.
- `/plan`:
  - Subscription block: cycle, WABAs, renews, ends on, past due, paused, canceled.
  - "Manage billing" (portal) and "Change Plan".
  - A `?checkout=success` notice.
- Past-due banner in the shell with "Update payment method".
- Trial banner, compare and upgrade links now go to the in-app pricing (`PRICING_PATH`), no longer to the landing.
- Env: `NEXT_PUBLIC_PADDLE_CLIENT_TOKEN`, `NEXT_PUBLIC_PADDLE_ENV`. `make fe-e2e` builds with a fake token.
- Strings: `pricing.*`, `plan.subscription.*`, `plan.pastDueBanner.*`, and 8 new `errors.*` in all 6 locales. "Paddle" is a glossary term and stays as is.
- Tests:
  - Vitest `pricing-plans.test.tsx` (Paddle and redirect mocked).
  - Playwright `e2e/pricing.spec.ts` (Paddle.js CDN stubbed): checkout per locale, closed, Agency, switch, past due -> portal, return from checkout.
  - The smoke suite covers `/plan/pricing/` in every locale.

### Docs
- `docs/runbooks/paddle-setup.md`: sandbox and live account, default payment link, the 10 prices matching the catalog, API key permissions, client token, notification destination and events, env and secrets, sandbox test with tunnel and test cards, going live, rotation.
- `backend/CLAUDE.md` and `frontend/CLAUDE.md` updated.

### Human steps
- Create the Paddle sandbox account and do runbook sections 1 to 5.
- Put the 10 price ids, the API key and the webhook secret into the dev stack, and the client token into the app build.

### Open
- **Pulumi (ticket 16):** add to the `billing` entry:
  - env `PAYMENTS_PROVIDER`, `PADDLE_ENV`, `PADDLE_PRICE_IDS`, `APP_URL`
  - SSM `paddle_api_key`, `paddle_webhook_secret`
  - a public route for `/billing/webhooks/paddle` (no auth at the edge; the signature is the auth)
- **Edge Worker (17):** must pass the raw body and the `Paddle-Signature` header to `/billing/webhooks/paddle` unchanged.
- **Discount codes (11):** `discount_code` is already passed through to Paddle.js `discountCode`. The admin creates codes via the Paddle API.
- **Regional pricing (34):** add Paddle price overrides per country. The catalog only shows list prices.
- **Transaction events** are only acknowledged and logged. Subscription events carry everything needed. A lost subscription event is repaired by Paddle's retries; a reconcile job via `get_subscription` is possible later.
- **Price changes:** existing subscribers keep their old Paddle price. A catalog price change also needs new Paddle prices and a migration plan.
- **Translations** were written by the agent and need a native review. vi and id checkouts show Paddle in the browser language, because Paddle has no checkout in those languages.
