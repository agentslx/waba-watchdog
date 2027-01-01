# 30 — Workspace Currency and daily FX

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** All money is shown in the Workspace Currency (default the WABA's Meta currency, user can change it), converted with daily ECB rates only when currencies differ.

**Blocked by:** 29

**Status:** done

- [x] Daily FX job (frankfurter.app) stores rates
- [x] Amounts kept in original currency; conversion at read time
- [x] Currency setting UI; locale-aware number formatting
- [x] Seam-1 tests with fixed rates

## Comments

Decisions (2026-12-27):

1. **`infra-fx` module**: one trait `FxRates` (`daily(date) -> DailyRates {date, rates}`) with impls behind features: `frankfurter` (HTTP client over `infra-http`) and `fake` (`FakeFx`, injectable per-date rates for tests). Rates are decimal strings (base EUR, implicit), never floats; EUR is the implicit base.
2. **Storage**: global `fx_rate` entity in `spend` (partition `fx_rate`, sort key date), one row per date: `date` + `rates` map (ISO 4217 -> units per 1 EUR). `put_if_absent`, never overwritten. Conversion between two non-EUR currencies crosses via EUR with fixed-point rounding to micros.
3. **Daily job**: schedule `update-fx` (`cron(0 16 * * ? *)`), one global run for all Workspaces. It skips the source when the UTC date is already stored, otherwise fetches and stores the rates under the date the source reports (weekend/holiday answers keep their real source date; idempotent, first writer wins).
4. **Read-time conversion**: `/spend/today`, `/spend/days` and `/spend/breakdown` convert each row into the Workspace Currency (`workspace::directory` settings) with the rate of the row's date or the latest stored rate at or before it. No rate (or missing currency in the map) keeps the row in its original currency. Response rows gain `converted: bool` and `rate_date: string | null`; all existing fields stay. Stored counters keep the original currency.
5. **Frontend**: the spend page shows a small caption near the estimate note explaining converted amounts are in the Workspace Currency (all 6 locales); `description` no longer says amounts stay per currency. The existing settings/onboarding currency selector was verified as is; `formatCurrency` formats the converted rows.
6. **Weekend/holiday storage (review fix)**: the daily job stores rates under the source's `fetched.date`, not the requested UTC date. A Saturday/Sunday read therefore resolves through `latest_at_or_before` to the latest published row (e.g. Friday) and reports that truthful `rate_date`; old rates are never relabeled as the requested day.
