# 28 — Rate Card and pricing engine

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The product can price any message: recipient country → Market → Rate Card price for the version effective at the message time, with the free Service tier and 'unpriced' for unknowns. The operator uploads new Rate Card versions in admin.

**Blocked by:** 19

**Status:** done

- [x] Versioned Rate Card CSV in repo loaded at deploy; admin upload with effective date and version history
- [x] Country from recipient phone number; country → Market map
- [x] Service: 1,000 free per calendar month per Phone Number, then Utility rate
- [x] Unknown country/category → unpriced, never guessed
- [x] Seam-2 tests (test-first) covering all rules

## Comments

- Built in a new product-only `spend` feature (ADR-0008), port 8086, edge prefix `/spend/admin/` (Cloudflare Access). Pricing engine: `spend::domain::usecases::price_message::price_message(&RateCardBook, &MessageToPrice) -> Price` (`Priced` | `Free` | `Unpriced(reason)`); load versions with `spend::load_rate_cards`; Service counters keyed by `service_month(at)` (UTC). Rules and CSV format: `backend/CLAUDE.md` "Rate Card and pricing".
- Country from the phone number stays in `ingest` (`recipient_country`, libphonenumber); the Rate Card version carries the country -> Market map (`*` = Meta's "Other").
- Repo card `backend/features/spend/rate_cards/2026-10-01.csv`: Market map complete, but only 14 Markets have rates (from `frontend/landing/src/lib/rates.ts` + Brazil authentication); every other cell is empty (unpriced). Human step: copy Meta's "USD list rates" CSV into this format and upload it in admin (or commit it), plus the 2027-01-01 card.
- Open points for later tickets: Service month in UTC (Meta uses the Messaging account time zone); `marketing_lite` and other new categories are unpriced until the Rate Card gets a column.
