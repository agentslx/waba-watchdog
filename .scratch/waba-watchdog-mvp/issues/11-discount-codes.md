# 11 — Discount Codes and founding-member offer

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The operator creates, edits and expires Discount Codes in the admin portal (saved in Paddle). Users redeem codes at checkout. The first 100 annual buyers get the founding-member price (40% off for life).

**Blocked by:** 10, 08

**Status:** done

- [x] Admin: create/edit/expire codes (percent or amount, Plans, expiry, max uses, regions) via Paddle API; Paddle is source of truth, local copy for display
- [x] Checkout accepts a code
- [x] Founding-member offer applied automatically to first 100 annual purchases; counter visible in admin
- [x] No public listing of codes
- [x] Seam-1 tests with fake Paddle API

## Comments

> **Superseded in parts (2026-12-27, code review SP-10).** The text below is history; where it differs, this note and the code win.
> - The founding-member counter is a hard cap now: the claim is one conditional transaction (`put_if_absent` member row + `put_if_version` counter only while `claimed < 100`), so `claimed` never passes 100 (`backend/features/billing/src/data/repository_impl.rs`).


**Done (agent).** Built:

### `infra-payments` (discounts)
- Port: `create_discount`, `update_discount`, `archive_discount`, `get_discount`, `find_discount(code)` (case-insensitive, active or archived). Types `DiscountDraft`, `Discount`, `DiscountAmount::{Percent, Flat{cents, currency}}`, `PlanPrice{plan, cycle}`, `DiscountStatus::{Active, Archived}`, new `Error::Conflict`.
- `CheckoutRequest`/`Checkout` gain `discount_id` (Paddle.js `discountId`); `Subscription` gains `discount_id` (Paddle `discount.id`).
- Paddle: `POST/PATCH/GET /discounts`, `GET /discounts?code=..&status=active,archived`. Plans map to price ids (Agency = base + per-WABA prices of the cycle). `enabled_for_checkout` always true; expire = `status: archived`; region note in `custom_data.note`; `discount_code_conflict` -> `Conflict`. Fractional percentages from the dashboard are rounded on read.
- Fake: `MemoryPayments::with_clock`, `discounts()`, `redeem_discount(id)` (Paddle counts `times_used` on completed transactions only).
- Tests: contract (memory + Paddle wiremock) for create/read/find/conflict/update/archive/unknown, discount on checkout and on the webhook Subscription; `tests/paddle.rs` for request bodies, flat amounts, query.

### `billing`
| Route | Does |
|---|---|
| `GET /billing/admin/discounts` | local copy, newest first, `?limit=1..100&cursor=` |
| `POST /billing/admin/discounts` | create in Paddle, then copy + audit (201) |
| `GET /billing/admin/discounts/{id}` | fresh from Paddle, refreshes the copy |
| `PUT /billing/admin/discounts/{id}` | replace terms |
| `POST /billing/admin/discounts/{id}/expire` | archive in Paddle (idempotent) |
| `GET/POST /billing/admin/founding` | counter view / set up the Paddle discount once |
- Input: code `[A-Z0-9]{1,32}` (uppercased), percent 1..100 or USD cents, Plans x cycles (empty = all), expiry in the future, usage limit (not below `times_used`), recur + intervals (null = for life), regions note (internal, Paddle cannot restrict by country). Errors 400 `invalid_*`/`reason_too_long`, 409 `code_exists`, 404, 503.
- Audit (one transaction with the copy): `billing.discount.created|updated|expired`, `billing.founding.set_up`. `AuditRecord.workspace_id` is now optional.
- Checkout: a typed code is checked with Paddle and refused with 422 `discount_code_invalid|expired|used_up|not_applicable`. Without a code, an annual checkout gets the founding discount by id. A typed code replaces the founding price. The founding discount's random code cannot be typed.
- Founding member: tables `billing_founding_offer` (discount id, limit 100, `claimed` atomic counter) and `billing_founding_member` (one row per Workspace). Offered while `claimed < 100`, or always to a Workspace that holds a seat ("for life"). A webhook Subscription with the discount (active/trialing/past_due) claims a seat: `put_if_absent` member + atomic add in one transaction, so retries and later updates never count twice. Checkouts opened before the last seat went can still finish: `claimed` is the true count and may pass 100; Paddle `usage_limit` 100 is a second cap. *(Superseded, see the note under Comments.)*
- `GET /billing` gains `founding_offer{available, percent_off, member}`; checkout response gains `discount_id`.
- Tests (Seam 1, fake payments + fake clock): `tests/discounts.rs` (13: create/list/audit, flat, validation, duplicate in any case, edit + audit, rename conflict, expire twice, valid/invalid/expired by date/used up/not applicable at checkout, refresh, paging, auth) and `tests/founding.rs` (8: not set up, set up once, applied/replaced, 99 -> 100 -> next pays list price, 2 concurrent buyers at 99 -> 101, retries and updates count once, other discounts don't count, Paddle fixture `subscription_created_founding_pro_annual`).

### Frontend
- App pricing: "Have a Discount Code?" field, translated errors next to it, Paddle.js `discountCode` or `discountId`; annual cards show the founding price (list price struck through, "40% off for life") when available; `/plan` notes a founding seat. All 6 locales.
- Admin `/discounts`: founding card (set up, claimed/limit, remaining, meter), list, create/edit drawer, expire with confirm and reason; audit labels. en + vi.
- Tests: Vitest (app pricing, admin `discounts.test.tsx`), Playwright (app `pricing.spec.ts` per locale, admin `ops.spec.ts` en + vi).

### Deployment
- Edge: new route `/billing/checkout` with `rateLimit` (stops code guessing; 20/min/IP) in `deployment/src/domains.ts` and `edge/wrangler.jsonc`. No new env or secret. New tables use the existing single table (indexes in slot GSI1).

### Human steps
- Paddle API key needs **Discounts read + write** (runbook section 3 updated).
- After deploy, admin portal `/discounts` -> **Set up in Paddle**, once in sandbox and once in live (runbook 7a). Sandbox test: Pro annual shows 40% off, counter goes to 1, a replay does not count again.

### Open
- Admin list shows the local copy; use counts refresh when a code is opened. Codes made in the Paddle dashboard work at checkout but are not in the list (no sync job).
- If Paddle succeeds but the local write fails, the code exists only in Paddle (a retry gets `code_exists`). A "sync from Paddle" action could fix this later.
- Plan change monthly -> annual of a live Subscription does not apply the founding discount (only new checkouts).
- The admin catalog reuses `errors.invalid_code` (also login). Rename later if it confuses.
- Translations by the agent need a native review.
