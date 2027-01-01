# 32 — Budgets with 80% and 100% Alerts

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** Users set a daily Budget per Workspace or WABA in the Workspace Currency; Alerts fire at 80% and 100% of the Workspace's local day, once each per day.

**Blocked by:** 30, 23

**Status:** done

- [x] Budget settings UI
- [x] Evaluation on spend updates; once-per-day dedupe per threshold
- [x] Playbook for Budget Alerts
- [x] Seam-1 tests with fake clock across timezones (incl. +5:30)

## Comments

- **Review fix (W1), manager decision — Workspace Budget semantics.** The
  Workspace Budget is a cap on TOTAL Workspace spend and is evaluated on
  EVERY spend write. A WABA Budget set for the writing WABA is evaluated
  too, against that WABA's own spend. A WABA Budget no longer replaces the
  Workspace Budget: both scopes are checked per write, each with its own
  once-per-day markers. UI hints updated in all 6 locales ("Applies to
  total Workspace spend."). Test added: every WABA has its own Budget and
  the Workspace Budget still fires at its threshold.
- **Review fix (W2), manager decision.** A transient Budget-evaluation
  failure after the webhook billing transaction commits is now
  log-and-continue (matching the poller path): on SNS redelivery
  `apply_billing` is a no-op, so failing the delivery would never retry
  the check. Accepted best-effort semantics; the next spend write
  re-evaluates.
- **Review fixes (S1, S2, S3, S5).** S1: action-webhook `scope.waba_id`
  is `null` for Workspace-scope Budget Alerts (wire doc: non-applicable
  fields are null, never ""). S2: both threshold set routes (app settings
  and admin) refuse a change that would leave `budget_warning_percent >
  budget_exceeded_percent` (422 `threshold_invalid_value`). S3: the
  alerts route-table doc comment lists every Alert type. S5: dropped the
  redundant date filter on `day_totals(date, date)` in `budgets.rs`.
- **Pre-existing flake found while verifying.** `budget_alert.rs` created
  the warning and exceeded Alerts in the same clock second, so the
  "newest first" list order depended on the alert-id hash (random
  Workspace id). Fixed with `clock.advance(1)` before the exceeded
  delivery, the same pattern `settings_api.rs` already uses.
