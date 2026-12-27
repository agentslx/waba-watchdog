# Paddle setup (human steps)

Payments run on Paddle Billing (ADR-0006, Paddle is Merchant of Record) behind `infra-payments` (backend, feature `paddle`) and Paddle.js (app, overlay checkout). Do this once in a **sandbox** account for `dev`, and again in the **live** account for `prod`. Sandbox and live are separate accounts with separate ids, keys and secrets.

Local work does not need Paddle: without `PAYMENTS_PROVIDER=paddle` the `billing` Lambda uses the in-memory fake (`MemoryPayments`). The fake cannot open a real checkout; use a sandbox account for a full local test (section 7).

## How it fits together

1. The pricing page (`/<locale>/plan/pricing/`) calls `POST /billing/checkout`. The backend checks the Plan, picks the Paddle price ids of the Workspace's Regional Band from `PADDLE_PRICE_IDS` (section 2a), and returns the Paddle.js arguments: items, `customData` (`workspace_id` + `workspace_token`, section 6a), customer email (or the existing Paddle customer id), checkout locale, success URL.
2. The app opens the Paddle.js overlay with those arguments (client-side token).
3. Paddle sends webhooks to `POST /billing/webhooks/paddle`. The backend checks `Paddle-Signature`, drops redeliveries by event id (marked only after the event was applied and announced, so a crash or bus outage means Paddle's retry applies it), checks the checkout binding (section 6a), keeps the newest Subscription snapshot by `occurred_at`, sets the Plan and Entitlements, and publishes `entitlements.changed`.
4. Plan changes of a live Subscription go through `POST /billing/subscription` (Paddle API `PATCH /subscriptions/{id}`, prorated immediately). Cancel, payment method and invoices are in the Paddle customer portal (`POST /billing/portal`).

Status mapping: `active` / `trialing` = the Subscription's Plan; `past_due` = Plan kept, banner "payment failed"; scheduled cancel = Plan kept until the period end; `canceled` / `paused` = Free. A purchase ends a running trial.

## 1. Account

1. Sandbox: https://sandbox-vendors.paddle.com/signup (no approval needed).
2. Live: https://vendors.paddle.com/signup. Live needs account verification (identity check) and **domain approval**: the app domain must show product, pricing, Terms, Refund Policy and Privacy Policy (landing pages, ticket 14). Each checkout domain is approved separately.
3. **Checkout -> Checkout settings**: set the **Default payment link** to the app origin (for example `https://app.<domain>/`). Paddle requires it before any checkout opens.
4. **Checkout -> Checkout settings -> Approved domains** (live): add the app domain.

## 2. Products and prices (must match `@waba/plans`)

Create three products: **WABA Watchdog Starter**, **WABA Watchdog Pro**, **WABA Watchdog Agency** (tax category *Standard digital goods / SaaS*). Then these ten prices, all USD, tax mode *account setting*, no trial (our trial runs without a card in the app):

| Key in `PADDLE_PRICE_IDS` | Product | Amount | Billing cycle | Quantity min / max |
|---|---|---|---|---|
| `starter_monthly` | Starter | 19.00 | every 1 month | 1 / 1 |
| `starter_annual` | Starter | 190.00 | every 1 year | 1 / 1 |
| `pro_monthly` | Pro | 49.00 | every 1 month | 1 / 1 |
| `pro_annual` | Pro | 490.00 | every 1 year | 1 / 1 |
| `agency_monthly` | Agency (base, 10 WABAs) | 149.00 | every 1 month | 1 / 1 |
| `agency_annual` | Agency (base, 10 WABAs) | 1490.00 | every 1 year | 1 / 1 |
| `agency_extra_waba_monthly` | Agency, extra WABA (11th to 50th) | 9.00 | every 1 month | 1 / 40 |
| `agency_extra_waba_annual` | Agency, extra WABA (11th to 50th) | 90.00 | every 1 year | 1 / 40 |
| `agency_bulk_waba_monthly` | Agency, extra WABA (51st on) | 6.00 | every 1 month | 1 / 950 |
| `agency_bulk_waba_annual` | Agency, extra WABA (51st on) | 60.00 | every 1 year | 1 / 950 |

Paddle has no tiered prices, so the Agency tiers are two per-WABA prices sold as quantities. For `N` WABAs the backend sends: base x1, extra x`min(N, 50) - 10`, bulk x`N - 50` (lines with 0 left out). Annual = 10 months (2 months free). These numbers come from `frontend/shared/plans/src/catalog.ts` (`extraWaba`) and `billing::domain::entities::plan` (`AGENCY_INCLUDED_WABAS`, `AGENCY_BULK_FROM`, `AGENCY_MAX_WABAS`); `tests/catalog.rs` fails if the two disagree. **When a price changes, change the catalog and Paddle together.** Existing subscribers keep their old price until you migrate them.

Copy each price id (`pri_...`) into one line:

```
PADDLE_PRICE_IDS=starter_monthly=pri_...,starter_annual=pri_...,pro_monthly=pri_...,pro_annual=pri_...,agency_monthly=pri_...,agency_annual=pri_...,agency_extra_waba_monthly=pri_...,agency_extra_waba_annual=pri_...,agency_bulk_waba_monthly=pri_...,agency_bulk_waba_annual=pri_...
```

All ten list keys are required; the Lambda refuses to start otherwise. Regional keys: section 2a.

### 2a. Regional prices (Regional Bands B and C, ticket 34)

Workspaces whose monitored Phone Numbers are all in discounted countries pay band B (-30%) or C (-50%). The band is decided by the backend from the countries `ingest` reports (`regional_band.countries`), never from the buyer's IP, billing address or the browser. These are **separate Paddle prices** on the same three products (not Paddle's per-country price overrides, which follow the buyer's location). Amounts: monthly = list monthly less the band's percent, rounded to whole dollars (half up); annual = 10 regional months. No Plan is sold monthly under $15, so Starter has **no monthly price** in B and C (annual only). Same settings as above (USD, tax mode account setting, no trial, same quantity limits).

| Key in `PADDLE_PRICE_IDS` | Product | Band B amount | Band C amount | Billing cycle |
|---|---|---|---|---|
| `starter_annual_b` / `_c` | Starter | 130.00 | 100.00 | every 1 year |
| `pro_monthly_b` / `_c` | Pro | 34.00 | 25.00 | every 1 month |
| `pro_annual_b` / `_c` | Pro | 340.00 | 250.00 | every 1 year |
| `agency_monthly_b` / `_c` | Agency (base, 10 WABAs) | 104.00 | 75.00 | every 1 month |
| `agency_annual_b` / `_c` | Agency (base, 10 WABAs) | 1040.00 | 750.00 | every 1 year |
| `agency_extra_waba_monthly_b` / `_c` | Agency, extra WABA (11th to 50th) | 6.00 | 5.00 | every 1 month |
| `agency_extra_waba_annual_b` / `_c` | Agency, extra WABA (11th to 50th) | 60.00 | 50.00 | every 1 year |
| `agency_bulk_waba_monthly_b` / `_c` | Agency, extra WABA (51st on) | 4.00 | 3.00 | every 1 month |
| `agency_bulk_waba_annual_b` / `_c` | Agency, extra WABA (51st on) | 40.00 | 30.00 | every 1 year |

That is 9 prices per band, 18 in total. Name them so they are easy to tell apart in the dashboard (for example "Pro monthly, band C"). The numbers come from `@waba/plans` (`REGIONAL_BANDS`, `regionalUsd`) and `billing::domain::entities::regional_band`; `tests/catalog.rs` fails if they disagree, and `frontend/shared/plans/catalog.json` (`prices`) lists the full table.

Append the ids to the same `PADDLE_PRICE_IDS` line, key = list key + `_b` or `_c`:

```
PADDLE_PRICE_IDS=<the ten list prices>,starter_annual_b=pri_...,pro_monthly_b=pri_...,...,agency_bulk_waba_annual_c=pri_...
```

- Regional keys are optional. A band is sold only when **all 9** of its prices are set; otherwise the Lambda logs a warning at cold start ("regional band has no complete prices") and that band's Workspaces see and pay list prices. So you can add band C first and band B later.
- Never add `starter_monthly_b` / `starter_monthly_c`: they would be ignored (Starter is annual-only in those bands).
- Country table: `REGIONAL_BANDS` in `frontend/shared/plans/src/catalog.ts` (band B and C countries; every other country is band A). Changing it: edit the catalog and `regional_band.rs` together.
- Band rule: the band with the **smallest** discount among all monitored Phone Numbers. A number whose country is unknown, a country not in the table, or no monitored number at all means band A. So one cheap-country number never lowers the price of a Workspace that also monitors a US number.
- Existing Subscriptions: a band change (numbers added or removed) does **not** re-price a Subscription; renewals keep the price that was bought. The next Plan change (other Plan, cycle or WABA count, `POST /billing/subscription`) or a new checkout after a cancel uses the band at that moment. To move a customer by hand, change the Subscription's items in the Paddle dashboard.
- Founding-member offer and Discount Codes restricted to a Plan cover that Plan's prices in every band. The founding discount's restriction is written once when it is set up (section 7a). **Create the regional prices before** "Set up in Paddle"; if the offer already exists in this account, add the 10 regional annual price ids (`starter_annual_b/c`, `pro_annual_b/c`, `agency_annual_b/c`, `agency_extra_waba_annual_b/c`, `agency_bulk_waba_annual_b/c`) to the founding discount's "Products/prices" restriction in the dashboard (the one allowed edit to that discount).

## 3. API key

**Developer tools -> Authentication -> API keys -> New API key**. Permissions: *Subscriptions* read + write, *Customer portal sessions* write, *Customers* read, *Discounts* read + write (Discount Codes and the founding-member offer, ticket 11). Key looks like `pdl_sdbx_apikey_...` (sandbox) or `pdl_live_apikey_...`. Store it as secret `paddle_api_key` (below). Never commit it.

## 4. Client-side token (app)

**Developer tools -> Authentication -> Client-side tokens -> New**. Looks like `test_...` (sandbox) or `live_...`. It is public (it goes into the static build) but only opens checkouts.

## 5. Webhook destination (notification destination)

**Developer tools -> Notifications -> New destination**:

- Type **URL**, URL `https://<api origin>/billing/webhooks/paddle` (dev: the `billing` Lambda URL or the edge Worker origin).
- Usage type **Platform** (all events), API version **1**.
- Events: `subscription.created`, `subscription.updated`, `subscription.activated`, `subscription.canceled`, `subscription.past_due`, `subscription.paused`, `subscription.resumed`, `subscription.trialing`, `transaction.completed`, `transaction.payment_failed`. Every `subscription.*` event carries the full Subscription; transaction events are only acknowledged.
- Save, then copy the **secret key** (`pdl_ntfset_...`) into secret `paddle_webhook_secret`.

The endpoint answers 200 for processed, duplicate and ignored events, 401 for a bad or stale signature, 200 `{"status":"unreadable"}` for a signed body it cannot read (for example a price that is not in `PADDLE_PRICE_IDS`; retries would fail the same way, so they are stopped): it logs an error with the event id (Sentry) and counts `event_error` on the admin health view; add the price, then replay the event from the dashboard notification log, 5xx on storage errors (Paddle retries).

## 6. Configuration

Backend (`billing` Lambda; Pulumi sets these from stack config `paddleEnvironment`, `paddlePriceIds`, `paddleApiKey`, `paddleWebhookSecret`, `paddleClientToken`, see `deployment/README.md`):

| Name | Kind | Value |
|---|---|---|
| `PAYMENTS_PROVIDER` | env | `paddle` (required when `APP_ENV=prod`) |
| `PADDLE_ENV` | env | `sandbox` (dev) or `production` (prod) |
| `PADDLE_PRICE_IDS` | env | section 2 |
| `PADDLE_SIGNATURE_TOLERANCE_SECS` | env | optional, default 300 (allowed clock difference of the signature `ts`) |
| `APP_URL` | env | app origin, for the checkout success URL `/<locale>/plan/?checkout=success` |
| `paddle_api_key` | secret | SSM `<SSM_PREFIX>/paddle_api_key` (env `PADDLE_API_KEY` locally) |
| `paddle_webhook_secret` | secret | SSM `<SSM_PREFIX>/paddle_webhook_secret` (env `PADDLE_WEBHOOK_SECRET` locally) |
| `checkout_binding_key` | secret | SSM `<SSM_PREFIX>/checkout_binding_key` (env `CHECKOUT_BINDING_KEY` locally; `make` exports a fake one). Section 6a. |

App (build time): `NEXT_PUBLIC_PADDLE_CLIENT_TOKEN` (section 4), `NEXT_PUBLIC_PADDLE_ENV` (`sandbox` default, or `production`). Without a token the pricing page shows "Checkout is not available".

## 6a. Checkout binding (`checkout_binding_key`)

`customData` is set in the browser, so a user could edit `workspace_id` and make a Subscription land on another Workspace. The checkout therefore also returns `workspace_token = "v1." + hex(HMAC-SHA256(key, "workspace:" + workspace_id))`. Paddle copies `custom_data` onto the Subscription, and the webhook applies a Subscription to a Workspace only when the token matches that Workspace, or when the Workspace already holds this Subscription (later updates, also after a key rotation). Anything else is answered `{"status":"ignored"}` and logged as a warning.

- Create: `pulumi config set --secret checkoutBindingKey "$(openssl rand -hex 32)" -s <stack>` (32+ characters, different per stack; required).
- Rotate: set `"<new>,<old>"` (comma list; new tokens use the first key, any key verifies), `pulumi up`; after a day (open checkouts are done) set `"<new>"` only. Subscriptions already bound keep working.
- Leaked key: replace it at once. Only an unbound Subscription with a forged token could be misplaced; check the warnings in the logs.

## 7. Test in the sandbox

1. Run `make dev-workspace` and, in another shell:
   `PAYMENTS_PROVIDER=paddle PADDLE_ENV=sandbox PADDLE_PRICE_IDS=... PADDLE_API_KEY=... PADDLE_WEBHOOK_SECRET=... make dev-billing` (`CHECKOUT_BINDING_KEY` comes from `make`).
2. Expose `:8083` for webhooks, for example `cloudflared tunnel --url http://localhost:8083`, and point a sandbox notification destination at `<tunnel>/billing/webhooks/paddle`.
3. `NEXT_PUBLIC_PADDLE_CLIENT_TOKEN=test_... make fe-dev`, open `/en/plan/pricing/`, buy Pro with a Paddle test card (`4242 4242 4242 4242`, any future expiry, CVC `100`; `4000 0027 6000 3184` asks for 3-D Secure).
4. Check: the Plan badge shows Pro, `/plan` shows the Subscription and "Manage billing" opens the portal. In the portal, cancel: the Plan stays until the period end. Use **Developer tools -> Simulations** to send `subscription.past_due` and `subscription.canceled`.
5. Redelivery: **Notifications -> event -> Replay**: the endpoint answers `{"status":"duplicate"}`.

## 7a. Discount Codes and the founding-member offer

- Discount Codes are made in the admin portal (`/discounts`), never in the Paddle dashboard: the portal writes them to Paddle (source of truth) and keeps a copy for its list. A code made in the dashboard still works at checkout but does not show in the portal list.
- Paddle cannot restrict a discount by country. The "regions" field is an internal note only (kept in the discount's custom data); regional prices are separate prices (section 2a).
- Founding-member offer: in the admin portal, `/discounts` -> **Set up in Paddle** (once per Paddle account, so once in sandbox and once in live). It creates one discount: 40% off, every renewal, annual prices of Starter, Pro and Agency, usage limit 100, no typed code. Checkout applies it by id to annual purchases while fewer than 100 Workspaces hold a seat; the portal shows claimed and remaining seats.
- Do not edit or archive the founding discount in the dashboard.
- Seat counter: a webhook Subscription with the discount claims a seat in one conditional transaction (member row `put_if_absent` + counter `put_if_version`, only while `claimed < 100`). Two webhooks racing for the last seat: one wins, the other retries, sees 100 and gets no seat. The counter never goes above 100.
- Paddle `usage_limit` (research, [create a discount](https://developer.paddle.com/api-reference/discounts/create-discount), Dec 2026):
  - It is the total number of redemptions for the whole discount, not per customer. `times_used` goes up when a transaction **completes**, not when the discount is applied to a checkout.
  - A redemption is a checkout, a transaction, or the first application to a Subscription. Renewals, midcycle changes and one-time charges of a Subscription do not count.
  - The limit is checked when the discount is applied, against the current `times_used`, so several checkouts open at the same time can all pass. Paddle says a discount "may be redeemed more times than this limit allows".
  - So Paddle's cap is not hard either. Our counter is the hard cap for seats. We keep `usage_limit` = 100 only as an abuse bound (the discount id is visible in the browser). A Workspace that buys again with the discount uses one more Paddle redemption but no new seat.
- Overflow (rare: checkouts opened before the 100th seat, finished after it): the customer paid the founding price but gets no seat. The webhook still applies the Plan and logs an error "founding discount used after all seats were taken: no seat" (Sentry) with the Workspace and Subscription ids. Operator action: decide case by case, either honor it (leave the price, note it) or change the Subscription to the full price in the Paddle dashboard and tell the customer. Never raise the seat limit in code for this.
- Sandbox check: set up the offer, buy Pro annual with a test card, and check that the Paddle checkout shows 40% off, the webhook claims a seat (portal counter 1), and a replayed webhook does not count it again.

## 8. Going live

1. Live account verified, domain approved, default payment link set (section 1).
2. Recreate the products and prices (list and regional, sections 2 and 2a) in the live account (ids differ from sandbox), new API key, client-side token and notification destination.
3. In the live admin portal, set up the founding-member offer again (section 7a): sandbox discounts do not exist in live.
4. Put the live values into the `prod` stack: `PADDLE_ENV=production`, live `PADDLE_PRICE_IDS`, SSM `paddle_api_key` and `paddle_webhook_secret`; build the app with the `live_...` token and `NEXT_PUBLIC_PADDLE_ENV=production`.
5. Make one real purchase with your own card on Starter monthly, check the webhook delivered (Notifications log) and the Plan changed, then refund it in the Paddle dashboard.
6. Payouts: **Business account -> Payouts**: wire (USD, SWIFT) or Payoneer; set a threshold high enough to keep the $15 wire fee rare (see `docs/research/payments-vendors.md`).

## Rotating secrets

- API key: create a new key, update SSM `paddle_api_key`, redeploy (or wait for a cold start), then revoke the old key.
- Webhook secret: Paddle may send several `h1` values while a secret rotates; the backend accepts any match. Update SSM `paddle_webhook_secret` right after rotating in the dashboard.
