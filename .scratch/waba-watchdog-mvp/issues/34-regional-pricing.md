# 34 — Regional pricing by monitored Phone Numbers

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Workspaces whose monitored Phone Numbers are in discounted regions see and pay regional prices (0 / -30 / -50% bands), with no monthly price under $15.

**Blocked by:** 10, 20

**Status:** done

- [x] Country-to-band table; band chosen from monitored Phone Numbers' country codes
- [x] Paddle prices per band; sub-\$15 discounted plans annual-only
- [x] Pricing page shows the right band
- [x] Seam-1 tests

## Comments

**Done (agent).**

### Band rule
- Bands: A list, B -30%, C -50% (`@waba/plans` `REGIONAL_BANDS`, `billing::domain::entities::regional_band`; `tests/catalog.rs` checks they match). B and C list their countries; every other country is A.
- A Workspace's band = the band with the **smallest discount** among its monitored Phone Numbers. A number with an unknown country, an unlisted country, or no monitored number at all means A. So one cheap-country number never lowers the price (the research doc's "most messages" idea was not used: it needs spend data and can be gamed by volume).
- Amounts: monthly = list monthly less the percent, whole dollars (half up); annual = 10 regional months. Starter 130/100 per year (annual only), Pro 34/340 and 25/250, Agency 104/1040 and 75/750, extra WABA 6 and 5, bulk WABA 4 and 3 per month.
- No monthly price under $15: Starter is annual-only in B and C (`cycleOffered` / `offered`). Agency per-WABA lines are not Plans, so the minimum does not apply to them.

### Country source
- `ingest` publishes `regional_band.countries` (`shared_entities::regional_band::BandCountries`: sorted ISO codes, count of numbers without a known country, total, `as_of`) after connect and remove, as a full snapshot. Country = libphonenumber on the display number (`recipient_country` rule: none unless certain). Only country codes leave `ingest`. Best effort (a bus outage never fails the connection). Later pollers that rediscover numbers (tickets 22/27) should call `report_band_countries` too.
- `billing` keeps the newest `as_of` per Workspace (`billing_band_countries`, conditional put), so redeliveries and out-of-order events are safe.
- The band mechanism is generic (billing, template); the country source (`ingest`) is product (ADR-0008).

### Checkout and Subscriptions
- The backend alone decides the band; the request cannot carry one. `GET /billing` returns `price_band`. Checkout and `POST /billing/subscription` charge the band's Paddle prices; a cycle the band does not sell is 422 `cycle_not_offered`.
- Paddle: separate prices per band, keys `<line>_<cycle>_b|c` in `PADDLE_PRICE_IDS` (runbook section 2a lists all 18). Regional keys are optional: a band whose prices are incomplete is not sold (warning at cold start) and its Workspaces pay list prices. Webhooks map any band's price id back to its Plan. Discounts restricted to a Plan cover all its bands.
- Band changes never re-price a running Subscription (renewals keep the bought price). The next Plan change (other Plan, cycle or WABA count) or a new checkout uses the band at that moment. Same Plan/cycle/WABAs is still `already_on_plan`.

### App
- Pricing page prices every card in the Workspace's band, shows a "Regional prices" note outside A, and on the monthly toggle shows and orders annual for annual-only Plans ("Annual billing only in your region"). New strings in all 6 locales; landing note now says "all of your monitored Phone Numbers".

### Tests
- Seam 2: `billing/tests/regional_band.rs` (written first), `tests/catalog.rs` (bands, countries, price table).
- Seam 1: `billing/tests/regional_pricing.rs` (band from events, out of order, checkout per band, annual-only, client cannot pick a band, incomplete band falls back, Plan change after a band change, regional webhook price), `ingest/tests/band_countries.rs`.
- Seam 3: `infra-payments` contract + Paddle cases for bands.
- Vitest (`@waba/plans`, `pricing-plans.test.tsx`), Playwright `e2e/pricing.spec.ts` (band C per locale).

### Deviations
- No feature flag: Regional Bands are a billing (template) pricing rule, not a product feature; the kill switch is removing a band's price ids (that band falls back to list prices).

### Human steps
- Create the 18 regional prices in the sandbox (and later live) Paddle account (runbook 2a) and append their ids to `PADDLE_PRICE_IDS` (stack config `paddlePriceIds`).
- If the founding-member offer is already set up in that account, add the 10 regional annual price ids to its restriction in the Paddle dashboard (runbook 2a).
- Native review of the new strings.
